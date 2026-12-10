#[derive(Clone, Debug, PartialEq)]
pub struct EventRange {
    pub total_range: std::ops::Range<usize>,
    pub note_ranges: Vec<std::ops::Range<usize>>,
}

#[cfg(test)]
pub fn find_all_event_ranges(yaml: &str) -> Vec<EventRange> {
    find_all_event_ranges_by_part(yaml)
        .into_iter()
        .flatten()
        .collect()
}

pub fn find_event_ranges_for_part(yaml: &str, target_part_idx: usize) -> Vec<EventRange> {
    let mut by_part = find_all_event_ranges_by_part(yaml);
    if target_part_idx < by_part.len() {
        by_part.swap_remove(target_part_idx)
    } else {
        Vec::new()
    }
}

pub fn find_all_event_ranges_by_part(yaml: &str) -> Vec<Vec<EventRange>> {
    let mut results_by_part: Vec<Vec<EventRange>> = Vec::new();
    let lines: Vec<&str> = yaml.lines().collect();
    if lines.is_empty() {
        return results_by_part;
    }

    let mut line_starts = Vec::with_capacity(lines.len());
    let mut offset = 0;
    for line in yaml.split_inclusive('\n') {
        line_starts.push(offset);
        offset += line.len();
    }
    while line_starts.len() < lines.len() {
        let last_start = *line_starts.last().unwrap_or(&0);
        let prev_len = lines[line_starts.len() - 1].len();
        line_starts.push(last_start + prev_len);
    }

    let mut in_parts = false;
    let mut parts_indent = 0;
    let mut part_item_indent: Option<usize> = None;
    let mut in_content = false;
    let mut content_indent = 0;
    let mut current_event_start_line: Option<usize> = None;
    let mut event_indent = 0;

    let finish_event = |start_line: usize,
                        end_line: usize,
                        results_by_part: &mut Vec<Vec<EventRange>>| {
        if results_by_part.is_empty() {
            results_by_part.push(Vec::new());
        }
        let results = results_by_part.last_mut().unwrap();
        let total_start = line_starts[start_line];
        let total_end = line_starts[end_line] + lines[end_line].len();

        let event_text = &yaml[total_start..total_end];
        if event_text.contains("type: tuplet")
            || event_text.contains("type: \"tuplet\"")
            || event_text.contains("type: 'tuplet'")
            || event_text.contains("type: grace")
            || event_text.contains("type: \"grace\"")
            || event_text.contains("type: 'grace'")
            || (event_text.contains("inner:") && event_text.contains("outer:"))
        {
            return;
        }

        let mut note_ranges = Vec::new();
        let mut in_notes = false;
        let mut notes_indent = 0;
        let mut current_note_start: Option<usize> = None;
        let mut note_indent = 0;

        for line_num in start_line..=end_line {
            let line = lines[line_num];
            let trimmed = line.trim();
            let indent = line.len() - line.trim_start().len();

            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }

            if trimmed.starts_with("notes:")
                || trimmed.ends_with("notes:")
                || trimmed.starts_with("kitNotes:")
                || trimmed.ends_with("kitNotes:")
            {
                in_notes = true;
                notes_indent = line
                    .find("notes:")
                    .or_else(|| line.find("kitNotes:"))
                    .unwrap_or(indent);
                continue;
            }

            if in_notes {
                if indent <= notes_indent && !trimmed.starts_with('-') {
                    if let Some(n_start) = current_note_start {
                        let prev = line_num.saturating_sub(1);
                        let n_end = line_starts[prev] + lines[prev].len();
                        note_ranges.push(n_start..n_end);
                        current_note_start = None;
                    }
                    in_notes = false;
                    continue;
                }

                if trimmed.starts_with('-') {
                    if let Some(n_start) = current_note_start {
                        if indent <= note_indent {
                            let prev = line_num.saturating_sub(1);
                            let n_end = line_starts[prev] + lines[prev].len();
                            note_ranges.push(n_start..n_end);
                            current_note_start = Some(line_starts[line_num]);
                            note_indent = indent;
                        }
                    } else {
                        current_note_start = Some(line_starts[line_num]);
                        note_indent = indent;
                    }
                }
            }
        }

        if let Some(n_start) = current_note_start {
            let n_end = line_starts[end_line] + lines[end_line].len();
            note_ranges.push(n_start..n_end);
        }

        if note_ranges.is_empty() {
            if let Some(pos) = event_text.find("notes:") {
                let after = &event_text[pos + 6..];
                if let Some(bracket_start) = after.find('[') {
                    let seq_text = &after[bracket_start + 1..];
                    let mut depth = 0;
                    let mut obj_start = None;
                    for (b_i, ch) in seq_text.char_indices() {
                        if ch == '{' {
                            if depth == 0 {
                                obj_start = Some(b_i);
                            }
                            depth += 1;
                        } else if ch == '}' {
                            depth -= 1;
                            if depth == 0 {
                                if let Some(s) = obj_start {
                                    let global_start = total_start + pos + 6 + bracket_start + 1 + s;
                                    let global_end = total_start + pos + 6 + bracket_start + 1 + b_i + 1;
                                    note_ranges.push(global_start..global_end);
                                    obj_start = None;
                                }
                            }
                        } else if ch == ']' && depth == 0 {
                            break;
                        }
                    }
                }
            }
        }

        results.push(EventRange {
            total_range: total_start..total_end,
            note_ranges,
        });
    };

    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        let indent = line.len() - line.trim_start().len();

        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        if trimmed == "parts:" || trimmed.starts_with("parts:") {
            if let Some(start_line) = current_event_start_line {
                let end_line = i.saturating_sub(1);
                finish_event(start_line, end_line, &mut results_by_part);
                current_event_start_line = None;
            }
            in_content = false;
            in_parts = true;
            parts_indent = indent;
            part_item_indent = None;
            continue;
        }

        if in_parts {
            if !trimmed.starts_with('-') && indent <= parts_indent {
                if let Some(start_line) = current_event_start_line {
                    let end_line = i.saturating_sub(1);
                    finish_event(start_line, end_line, &mut results_by_part);
                    current_event_start_line = None;
                }
                in_content = false;
                in_parts = false;
            } else if trimmed.starts_with('-') {
                match part_item_indent {
                    None => {
                        part_item_indent = Some(indent);
                        results_by_part.push(Vec::new());
                    }
                    Some(p_indent) if indent == p_indent => {
                        if let Some(start_line) = current_event_start_line {
                            let end_line = i.saturating_sub(1);
                            finish_event(start_line, end_line, &mut results_by_part);
                            current_event_start_line = None;
                        }
                        in_content = false;
                        results_by_part.push(Vec::new());
                    }
                    _ => {}
                }
            }
        }

        if !in_content && trimmed.contains("content:") && trimmed.contains("duration:") {
            if let Some(start_line) = current_event_start_line {
                let end_line = i.saturating_sub(1);
                finish_event(start_line, end_line, &mut results_by_part);
                current_event_start_line = None;
            }
            finish_event(i, i, &mut results_by_part);
            continue;
        }

        if trimmed.starts_with("content:") || trimmed.ends_with("content:") {
            if let Some(start_line) = current_event_start_line {
                let end_line = i.saturating_sub(1);
                finish_event(start_line, end_line, &mut results_by_part);
                current_event_start_line = None;
            }
            if !in_content {
                in_content = true;
                content_indent = line.find("content:").unwrap_or(indent);
            }
            continue;
        }

        if in_content {
            if (trimmed.starts_with('-') && indent < content_indent)
                || (!trimmed.starts_with('-') && indent <= content_indent)
            {
                if let Some(start_line) = current_event_start_line {
                    let end_line = i.saturating_sub(1);
                    finish_event(start_line, end_line, &mut results_by_part);
                    current_event_start_line = None;
                }
                in_content = false;
                continue;
            }

            if trimmed.starts_with('-') {
                if let Some(start_line) = current_event_start_line {
                    if indent <= event_indent {
                        let end_line = i.saturating_sub(1);
                        finish_event(start_line, end_line, &mut results_by_part);
                        current_event_start_line = Some(i);
                        event_indent = indent;
                    }
                } else {
                    current_event_start_line = Some(i);
                    event_indent = indent;
                }
            }
        }
    }

    if let Some(start_line) = current_event_start_line {
        let end_line = lines.len().saturating_sub(1);
        finish_event(start_line, end_line, &mut results_by_part);
    }

    results_by_part
}

/// Calculates the exact microtonal Pitch for a given string and fret (including custom fretboards).
pub fn calculate_pitch_for_string_fret(
    part: &crate::mnx::Part,
    string: u8,
    fret: i32,
) -> Option<crate::mnx::Pitch> {
    calculate_pitch_for_string_decimal_fret_with_ref(part, string, fret as f64, None)
}

/// Calculates the exact microtonal or custom-fretboard Pitch for a given string and decimal fret (e.g. `1.5`).
pub fn calculate_pitch_for_string_decimal_fret(
    part: &crate::mnx::Part,
    string: u8,
    decimal_fret: f64,
) -> Option<crate::mnx::Pitch> {
    calculate_pitch_for_string_decimal_fret_with_ref(part, string, decimal_fret, None)
}

/// Calculates the exact microtonal or custom-fretboard Pitch for a given string and decimal fret,
/// with an optional `1/1` reference note for Ratio/Cents open strings.
pub fn calculate_pitch_for_string_decimal_fret_with_ref(
    part: &crate::mnx::Part,
    string: u8,
    decimal_fret: f64,
    ref_note: Option<&crate::mnx::ReferenceNoteSpec>,
) -> Option<crate::mnx::Pitch> {
    let string_pitch = part.get_string_tuning(string)?;
    let edo = part.edo();

    if let Some(custom_frets) = &part.ext.custom_frets {
        if !custom_frets.is_empty() {
            let ref_hz = ref_note.map(|rn| rn.frequency_hz).unwrap_or(261.626);
            let mode =
                crate::fretboard_editor::classify_fretboard_alter_mode(custom_frets, ref_hz);
            if decimal_fret.abs() < 1e-4 {
                return Some(crate::fretboard_editor::calculate_custom_fret_pitch_with_ref(
                    &string_pitch,
                    None,
                    &mode,
                    edo,
                    ref_note,
                ));
            }
            if let Some(cf) = custom_frets
                .iter()
                .find(|f| (f.fret_number - decimal_fret).abs() < 0.05 && f.strings.contains(&string))
            {
                return Some(crate::fretboard_editor::calculate_custom_fret_pitch_with_ref(
                    &string_pitch,
                    Some(cf),
                    &mode,
                    edo,
                    ref_note,
                ));
            }
        }
    }

    if decimal_fret.abs() < 1e-4 && string_pitch.is_ratio_or_cents_step() {
        let mut p = string_pitch.clone();
        if p.ext.name.is_none() {
            let ref_name = ref_note.map(|rn| {
                rn.pitch
                    .ext
                    .name
                    .as_deref()
                    .unwrap_or(rn.pitch.step.as_str())
            });
            p.ext.name = Some(crate::fretboard_editor::resolve_open_string_53edo_name(
                &p, edo, ref_name,
            ));
        }
        return Some(p);
    }

    let capo_fret = part.capo_fret();
    let step_multiplier = part.step_multiplier();
    let tuning_calc = crate::edo::EdoTuning::new(edo);
    let string_base = tuning_calc.pitch_to_steps(&string_pitch);
    let physical_capo_steps = (capo_fret as i32) * step_multiplier;
    let physical_fret_steps = (decimal_fret.round() as i32) * step_multiplier;
    let played_steps = string_base + physical_capo_steps + physical_fret_steps;
    Some(tuning_calc.steps_to_pitch(played_steps))
}

/// Helper to parse the `string: <n>` value out of an individual note YAML block text.
#[cfg(test)]
pub fn get_note_string_from_text(note_text: &str) -> Option<u8> {
    if let Some(pos) = note_text.find("string:") {
        let after = note_text[pos + "string:".len()..].trim_start();
        let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(s) = digits.parse::<u8>() {
            return Some(s);
        }
    }
    None
}

pub fn new_blank_event(duration: crate::mnx::Duration) -> crate::mnx::Event {
    crate::mnx::Event {
        duration,
        ..Default::default()
    }
}

fn new_rest_event(duration: crate::mnx::Duration) -> crate::mnx::Event {
    crate::mnx::Event {
        duration,
        rest: Some(crate::mnx::Rest {}),
        ..Default::default()
    }
}

pub fn make_rest_items_for_beats(mut rem_beats: f64) -> Vec<crate::mnx::SequenceItem> {
    if let Some(single_dur) = crate::validate::quarter_beats_to_duration(rem_beats) {
        return vec![crate::mnx::SequenceItem::Event(new_rest_event(single_dur))];
    }
    let mut items = Vec::new();
    let bases = [
        ("whole", 4.0),
        ("half", 2.0),
        ("quarter", 1.0),
        ("eighth", 0.5),
        ("16th", 0.25),
        ("32nd", 0.125),
        ("64th", 0.0625),
    ];
    while rem_beats > 0.01 {
        if let Some(rem_dur) = crate::validate::quarter_beats_to_duration(rem_beats) {
            items.push(crate::mnx::SequenceItem::Event(new_rest_event(rem_dur)));
            break;
        }
        let mut matched = false;
        for &(b, val) in &bases {
            if rem_beats >= val - 1e-4 {
                items.push(crate::mnx::SequenceItem::Event(new_rest_event(
                    crate::mnx::Duration {
                        base: b.to_string(),
                        dots: None,
                        multiple: None,
                    },
                )));
                rem_beats -= val;
                matched = true;
                break;
            }
        }
        if !matched {
            break;
        }
    }
    items
}

pub fn fill_measure_to_capacity_with_rests(
    measure: &mut crate::mnx::Measure,
    expected_beats: f64,
) {
    if measure.sequences.is_empty() {
        measure.sequences.push(crate::mnx::Sequence {
            comment: None,
            content: make_rest_items_for_beats(expected_beats),
        });
        return;
    }
    let seq = &mut measure.sequences[0];
    let has_any_notes = seq.events().any(|ev| ev.has_any_notes());
    if !has_any_notes {
        // Measure has no music in it: replace with a single rest spanning the full measure
        seq.content = make_rest_items_for_beats(expected_beats);
        return;
    }
    // Convert any trailing blank events into rests first
    for item in &mut seq.content {
        if let crate::mnx::SequenceItem::Event(ev) = item {
            if ev.is_blank() {
                ev.rest = Some(crate::mnx::Rest {});
            }
        }
    }
    let current_beats = seq.total_beats();
    if current_beats + 1e-4 < expected_beats {
        let rem = expected_beats - current_beats;
        seq.content.extend(make_rest_items_for_beats(rem));
    }
}

/// Replaces the fret number and pitch of the given note inside `doc`.
#[cfg(test)]
pub fn update_note_in_doc(
    doc: &mut crate::mnx::MnxDocument,
    event_idx: usize,
    note_idx: usize,
    new_fret: i32,
    new_pitch: Option<&crate::mnx::Pitch>,
) -> bool {
    update_note_in_doc_part(doc, 0, event_idx, note_idx, new_fret, new_pitch)
}

pub fn update_note_in_doc_part(
    doc: &mut crate::mnx::MnxDocument,
    part_idx: usize,
    event_idx: usize,
    note_idx: usize,
    new_fret: i32,
    new_pitch: Option<&crate::mnx::Pitch>,
) -> bool {
    let paths = doc.get_flattened_event_paths_for_part(part_idx);
    let Some(&path) = paths.get(event_idx) else {
        return false;
    };
    let Some(ev) = doc.get_event_mut_at_part_path(part_idx, path) else {
        return false;
    };
    let Some(note) = ev.notes.get_mut(note_idx) else {
        return false;
    };
    note.fret = Some(new_fret);
    note.decimal_fret = None;
    note.muted = None;
    if let Some(pitch) = new_pitch {
        note.pitch = pitch.clone();
    }
    true
}

/// Replaces the fret number and pitch of the given note inside yaml_text and returns the updated YAML string.
#[cfg(test)]
pub fn update_note_in_yaml(
    yaml: &str,
    event_idx: usize,
    note_idx: usize,
    new_fret: i32,
    new_pitch: Option<&crate::mnx::Pitch>,
) -> Option<String> {
    let mut doc = serde_saphyr::from_str::<crate::mnx::MnxDocument>(yaml).ok()?;
    if !update_note_in_doc(&mut doc, event_idx, note_idx, new_fret, new_pitch) {
        return None;
    }
    serde_saphyr::to_string(&doc).ok()
}

/// Updates an existing note on `target_string` in `event_idx`, or appends a new note on `target_string` to `event_idx` if none exists.
#[cfg(test)]
pub fn set_or_add_note_on_string_in_doc(
    doc: &mut crate::mnx::MnxDocument,
    event_idx: usize,
    target_string: u8,
    new_fret: i32,
    new_pitch: Option<&crate::mnx::Pitch>,
) -> bool {
    set_or_add_decimal_note_on_string_in_doc_part(
        doc,
        0,
        event_idx,
        target_string,
        new_fret as f64,
        new_pitch,
    )
}

pub fn set_or_add_note_on_string_in_doc_part(
    doc: &mut crate::mnx::MnxDocument,
    part_idx: usize,
    event_idx: usize,
    target_string: u8,
    new_fret: i32,
    new_pitch: Option<&crate::mnx::Pitch>,
) -> bool {
    set_or_add_decimal_note_on_string_in_doc_part(
        doc,
        part_idx,
        event_idx,
        target_string,
        new_fret as f64,
        new_pitch,
    )
}

/// Updates an existing note on `target_string` in `event_idx` with a whole or decimal fret (e.g. `1.5`), or appends a new note.
#[cfg(test)]
pub fn set_or_add_decimal_note_on_string_in_doc(
    doc: &mut crate::mnx::MnxDocument,
    event_idx: usize,
    target_string: u8,
    decimal_fret: f64,
    new_pitch: Option<&crate::mnx::Pitch>,
) -> bool {
    set_or_add_decimal_note_on_string_in_doc_part(
        doc,
        0,
        event_idx,
        target_string,
        decimal_fret,
        new_pitch,
    )
}

pub fn set_or_add_decimal_note_on_string_in_doc_part(
    doc: &mut crate::mnx::MnxDocument,
    part_idx: usize,
    event_idx: usize,
    target_string: u8,
    decimal_fret: f64,
    new_pitch: Option<&crate::mnx::Pitch>,
) -> bool {
    let paths = doc.get_flattened_event_paths_for_part(part_idx);
    let Some(&path) = paths.get(event_idx) else {
        return false;
    };
    let Some(ev) = doc.get_event_mut_at_part_path(part_idx, path) else {
        return false;
    };
    ev.rest = None;

    let int_fret = decimal_fret.round() as i32;
    let is_decimal = (decimal_fret - (int_fret as f64)).abs() >= 0.05;
    let dec_opt = if is_decimal {
        Some((decimal_fret * 10.0).round() / 10.0)
    } else {
        None
    };

    if let Some(existing) = ev.notes.iter_mut().find(|n| n.string == Some(target_string)) {
        existing.fret = Some(int_fret);
        existing.decimal_fret = dec_opt;
        existing.muted = None;
        if let Some(p) = new_pitch {
            existing.pitch = p.clone();
        }
    } else {
        let pitch = new_pitch.cloned().unwrap_or(crate::mnx::Pitch {
            step: "C".to_string(),
            alter: None,
            octave: 4,
            ext: crate::mnx::PitchExt::default(),
        });
        ev.notes.push(crate::mnx::Note {
            pitch,
            ext: crate::mnx::NoteExt {
                string: Some(target_string),
                fret: Some(int_fret),
                decimal_fret: dec_opt,
                ..Default::default()
            },
            ..Default::default()
        });
    }
    true
}

/// Replaces all notes in `event_idx` with the given `string -> fret` chord map (used by Grid Controller Input Mode).
#[cfg(test)]
pub fn set_chord_on_event_in_doc(
    doc: &mut crate::mnx::MnxDocument,
    event_idx: usize,
    chord: &std::collections::BTreeMap<u8, i32>,
) -> bool {
    set_chord_on_event_in_doc_part(doc, 0, event_idx, chord)
}

pub fn set_chord_on_event_in_doc_part(
    doc: &mut crate::mnx::MnxDocument,
    part_idx: usize,
    event_idx: usize,
    chord: &std::collections::BTreeMap<u8, i32>,
) -> bool {
    let part_clone = match doc.parts.get(part_idx).cloned() {
        Some(p) => p,
        None => return false,
    };

    if part_clone.is_percussion() {
        let mut new_kit_notes = Vec::new();
        for (&line_num, &col_val) in chord {
            let Some((comp_id, comp)) = part_clone.kit_component_for_line(line_num) else {
                continue;
            };
            let sym_opt = if col_val <= 0 {
                Some(comp.effective_default_symbol().to_string())
            } else {
                let map_idx = (col_val - 1) as usize;
                match comp.ext.symbol_sounds.get(map_idx) {
                    Some((sym, _)) => Some(sym.clone()),
                    None => continue,
                }
            };
            new_kit_notes.push(crate::mnx::KitNote {
                id: None,
                kit_component: comp_id,
                ext: crate::mnx::KitNoteExt {
                    symbol: sym_opt,
                    sound_override: None,
                },
            });
        }
        if new_kit_notes.is_empty() {
            return false;
        }
        let paths = doc.get_flattened_event_paths_for_part(part_idx);
        let Some(&path) = paths.get(event_idx) else {
            return false;
        };
        let Some(ev) = doc.get_event_mut_at_part_path(part_idx, path) else {
            return false;
        };
        ev.rest = None;
        ev.notes.clear();
        ev.kit_notes = new_kit_notes;
        return true;
    }

    let ref_note = doc
        .global
        .ext
        .tuning
        .as_ref()
        .and_then(|t| t.reference_note.as_ref())
        .cloned();
    let paths = doc.get_flattened_event_paths_for_part(part_idx);
    let Some(&path) = paths.get(event_idx) else {
        return false;
    };
    let Some(ev) = doc.get_event_mut_at_part_path(part_idx, path) else {
        return false;
    };
    ev.rest = None;
    ev.notes.clear();

    for (&string_num, &fret_val) in chord {
        let pitch = calculate_pitch_for_string_decimal_fret_with_ref(
            &part_clone,
            string_num,
            fret_val as f64,
            ref_note.as_ref(),
        )
        .unwrap_or(crate::mnx::Pitch {
            step: "C".to_string(),
            alter: None,
            octave: 4,
            ext: crate::mnx::PitchExt::default(),
        });
        ev.notes.push(crate::mnx::Note {
            pitch,
            ext: crate::mnx::NoteExt {
                string: Some(string_num),
                fret: Some(fret_val),
                ..Default::default()
            },
            ..Default::default()
        });
    }
    true
}

/// Updates an existing note on `target_string` in `event_idx`, or appends a new note on `target_string` to `event_idx` if none exists.
#[cfg(test)]
pub fn set_or_add_note_on_string(
    yaml: &str,
    event_idx: usize,
    target_string: u8,
    new_fret: i32,
    new_pitch: Option<&crate::mnx::Pitch>,
) -> Option<String> {
    let mut doc = serde_saphyr::from_str::<crate::mnx::MnxDocument>(yaml).ok()?;
    if !set_or_add_note_on_string_in_doc(&mut doc, event_idx, target_string, new_fret, new_pitch) {
        return None;
    }
    serde_saphyr::to_string(&doc).ok()
}

pub fn set_or_add_kit_note_on_line_in_doc_part(
    doc: &mut crate::mnx::MnxDocument,
    part_idx: usize,
    event_idx: usize,
    target_line: u8,
    symbol: &str,
) -> bool {
    let comp_id = match doc
        .parts
        .get(part_idx)
        .and_then(|p| p.kit_component_for_line(target_line))
    {
        Some((id, _)) => id,
        None => return false,
    };

    let paths = doc.get_flattened_event_paths_for_part(part_idx);
    let Some(&path) = paths.get(event_idx) else {
        return false;
    };
    let Some(ev) = doc.get_event_mut_at_part_path(part_idx, path) else {
        return false;
    };
    ev.rest = None;

    let sym_opt = if symbol.trim().is_empty() {
        None
    } else {
        Some(symbol.trim().to_string())
    };

    if let Some(existing) = ev
        .kit_notes
        .iter_mut()
        .find(|kn| kn.kit_component == comp_id)
    {
        existing.ext.symbol = sym_opt;
    } else {
        ev.kit_notes.push(crate::mnx::KitNote {
            id: None,
            kit_component: comp_id,
            ext: crate::mnx::KitNoteExt {
                symbol: sym_opt,
                sound_override: None,
            },
        });
    }
    true
}

/// Removes the note on `target_string` from the event at `event_idx` in `doc`.
#[cfg(test)]
pub fn remove_note_on_string_in_doc(
    doc: &mut crate::mnx::MnxDocument,
    event_idx: usize,
    target_string: u8,
) -> bool {
    remove_note_on_string_in_doc_part(doc, 0, event_idx, target_string)
}

pub fn remove_note_on_string_in_doc_part(
    doc: &mut crate::mnx::MnxDocument,
    part_idx: usize,
    event_idx: usize,
    target_string: u8,
) -> bool {
    let comp_id_for_line = doc
        .parts
        .get(part_idx)
        .and_then(|p| p.kit_component_for_line(target_string))
        .map(|(id, _)| id);

    let paths = doc.get_flattened_event_paths_for_part(part_idx);
    let Some(&path) = paths.get(event_idx) else {
        return false;
    };
    let Some(ev) = doc.get_event_mut_at_part_path(part_idx, path) else {
        return false;
    };
    let initial_len = ev.notes.len();
    ev.notes.retain(|n| n.string != Some(target_string));
    let mut removed = ev.notes.len() != initial_len;

    if let Some(comp_id) = comp_id_for_line {
        let initial_kit_len = ev.kit_notes.len();
        ev.kit_notes.retain(|kn| kn.kit_component != comp_id);
        if ev.kit_notes.len() != initial_kit_len {
            removed = true;
        }
    }
    removed
}

/// Removes the note on `target_string` from the event at `event_idx`.
#[cfg(test)]
pub fn remove_note_on_string(yaml: &str, event_idx: usize, target_string: u8) -> Option<String> {
    let mut doc = serde_saphyr::from_str::<crate::mnx::MnxDocument>(yaml).ok()?;
    if !remove_note_on_string_in_doc(&mut doc, event_idx, target_string) {
        return None;
    }
    serde_saphyr::to_string(&doc).ok()
}

/// Replaces the `duration` property of the event at `event_idx` with `new_duration` in `doc`.
#[cfg(test)]
pub fn update_event_duration_in_doc(
    doc: &mut crate::mnx::MnxDocument,
    event_idx: usize,
    new_duration: &crate::mnx::Duration,
) -> bool {
    update_event_duration_in_doc_part(doc, 0, event_idx, new_duration)
}

pub fn update_event_duration_in_doc_part(
    doc: &mut crate::mnx::MnxDocument,
    part_idx: usize,
    event_idx: usize,
    new_duration: &crate::mnx::Duration,
) -> bool {
    let paths = doc.get_flattened_event_paths_for_part(part_idx);
    let Some(&path) = paths.get(event_idx) else {
        return false;
    };
    let Some(ev) = doc.get_event_mut_at_part_path(part_idx, path) else {
        return false;
    };
    ev.duration = new_duration.clone();
    true
}

/// Replaces the `duration` property of the event at `event_idx` with `new_duration`.
#[cfg(test)]
pub fn update_event_duration_in_yaml(
    yaml: &str,
    event_idx: usize,
    new_duration: &crate::mnx::Duration,
) -> Option<String> {
    let mut doc = serde_saphyr::from_str::<crate::mnx::MnxDocument>(yaml).ok()?;
    if !update_event_duration_in_doc(&mut doc, event_idx, new_duration) {
        return None;
    }
    serde_saphyr::to_string(&doc).ok()
}

/// Updates an existing `bpm:` entry inside the first global measure's `tempos` list,
/// or inserts a `tempos:` block into the first global measure if none is present.
pub fn set_bpm_in_doc(doc: &mut crate::mnx::MnxDocument, new_bpm: f64) {
    if doc.global.measures.is_empty() {
        doc.global.measures.push(crate::mnx::GlobalMeasure {
            time: Some(crate::mnx::TimeSignature { count: 4, unit: 4 }),
            ..Default::default()
        });
    }

    if let Some(tempo) = doc
        .global
        .measures
        .iter_mut()
        .flat_map(|m| m.tempos.iter_mut())
        .next()
    {
        tempo.bpm = new_bpm;
    } else {
        doc.global.measures[0].tempos.push(crate::mnx::Tempo {
            id: None,
            bpm: new_bpm,
            value: crate::mnx::Duration {
                base: "quarter".to_string(),
                dots: None,
                multiple: None,
            },
            location: None,
        });
    }
}

#[cfg(test)]
pub fn set_bpm_in_yaml(yaml: &str, new_bpm: f64) -> String {
    let Ok(mut doc) = serde_saphyr::from_str::<crate::mnx::MnxDocument>(yaml) else {
        return yaml.to_string();
    };
    set_bpm_in_doc(&mut doc, new_bpm);
    serde_saphyr::to_string(&doc).unwrap_or_else(|_| yaml.to_string())
}

/// Appends a new measure to `global/measures` and to all parts in `doc`, containing a single blank note with `duration`.
#[cfg(test)]
pub fn add_measure_to_doc(
    doc: &mut crate::mnx::MnxDocument,
    duration: &crate::mnx::Duration,
) -> bool {
    add_measure_to_doc_part(doc, 0, duration)
}

pub fn add_measure_to_doc_part(
    doc: &mut crate::mnx::MnxDocument,
    active_part_idx: usize,
    duration: &crate::mnx::Duration,
) -> bool {
    if doc.parts.is_empty() {
        return false;
    }
    doc.ensure_measure_parity();

    // If there are multiple parts, ensure the previous final measure in non-active parts
    // is filled to capacity with rests so it doesn't become an incomplete non-final measure.
    if doc.parts.len() > 1 && !doc.global.measures.is_empty() {
        let prev_last_m = doc.global.measures.len() - 1;
        let expected_beats =
            crate::validate::get_time_signature_for_measure(doc, prev_last_m).expected_quarter_beats();
        for (p_idx, part) in doc.parts.iter_mut().enumerate() {
            if p_idx != active_part_idx {
                if let Some(m) = part.measures.get_mut(prev_last_m) {
                    fill_measure_to_capacity_with_rests(m, expected_beats);
                }
            }
        }
    }

    if doc.global.measures.is_empty() {
        let last_time = crate::mnx::TimeSignature { count: 4, unit: 4 };
        doc.global.measures.push(crate::mnx::GlobalMeasure {
            time: Some(last_time),
            ..Default::default()
        });
    } else {
        doc.global.measures.push(crate::mnx::GlobalMeasure::default());
    }

    let new_m_idx = doc.global.measures.len() - 1;
    let new_expected_beats =
        crate::validate::get_time_signature_for_measure(doc, new_m_idx).expected_quarter_beats();

    for (p_idx, part) in doc.parts.iter_mut().enumerate() {
        let content = if p_idx == active_part_idx {
            vec![crate::mnx::SequenceItem::Event(new_blank_event(
                duration.clone(),
            ))]
        } else {
            make_rest_items_for_beats(new_expected_beats)
        };
        part.measures.push(crate::mnx::Measure {
            comment: None,
            beams: None,
            arpeggios: None,
            sequences: vec![crate::mnx::Sequence {
                comment: None,
                content,
            }],
        });
    }
    true
}

/// Appends a new measure to `global/measures` and to the first part in `yaml_text`, containing a single blank note with `duration`.
#[cfg(test)]
pub fn add_measure_to_yaml(yaml: &str, duration: &crate::mnx::Duration) -> Option<String> {
    let mut doc = serde_saphyr::from_str::<crate::mnx::MnxDocument>(yaml).ok()?;
    if !add_measure_to_doc(&mut doc, duration) {
        return None;
    }
    serde_saphyr::to_string(&doc).ok()
}

/// Appends a new blank note (notes: []) to the last measure of the first part in `doc`.
#[cfg(test)]
pub fn add_blank_note_to_last_measure_in_doc(
    doc: &mut crate::mnx::MnxDocument,
    duration: &crate::mnx::Duration,
) -> bool {
    add_blank_note_to_last_measure_in_doc_part(doc, 0, duration)
}

pub fn add_blank_note_to_last_measure_in_doc_part(
    doc: &mut crate::mnx::MnxDocument,
    part_idx: usize,
    duration: &crate::mnx::Duration,
) -> bool {
    let Some(last_m_idx) = doc
        .parts
        .get(part_idx)
        .and_then(|p| p.measures.len().checked_sub(1))
    else {
        return false;
    };
    add_blank_note_to_measure_in_doc_part(doc, part_idx, last_m_idx, duration)
}

pub fn add_blank_note_to_measure_in_doc_part(
    doc: &mut crate::mnx::MnxDocument,
    part_idx: usize,
    measure_idx: usize,
    duration: &crate::mnx::Duration,
) -> bool {
    let Some(seq) = doc
        .parts
        .get_mut(part_idx)
        .and_then(|p| p.measures.get_mut(measure_idx))
        .and_then(|m| m.sequences.first_mut())
    else {
        return false;
    };
    seq.content
        .push(crate::mnx::SequenceItem::Event(new_blank_event(
            duration.clone(),
        )));
    true
}

/// If `measure_idx` in `part_idx` currently contains only a single default full-measure rest
/// (1 event with `rest.is_some()` and `notes.is_empty()` spanning the measure), replaces it
/// with a single blank note (`rest: None`, `notes: []`) of `duration`.
pub fn replace_default_rest_with_blank_note_in_doc_part(
    doc: &mut crate::mnx::MnxDocument,
    part_idx: usize,
    measure_idx: usize,
    duration: &crate::mnx::Duration,
) -> bool {
    let expected_beats =
        crate::validate::get_time_signature_for_measure(doc, measure_idx).expected_quarter_beats();
    let Some(seq) = doc
        .parts
        .get_mut(part_idx)
        .and_then(|p| p.measures.get_mut(measure_idx))
        .and_then(|m| m.sequences.first_mut())
    else {
        return false;
    };
    let is_default_full_rest = {
        let mut evs = seq.events();
        matches!(
            (evs.next(), evs.next()),
            (Some(ev), None)
                if ev.rest.is_some()
                    && !ev.has_any_notes()
                    && (seq.total_beats() - expected_beats).abs() < 1e-3
        )
    };
    if !is_default_full_rest {
        return false;
    }
    seq.content = vec![crate::mnx::SequenceItem::Event(new_blank_event(
        duration.clone(),
    ))];
    true
}

/// Appends a new blank note (notes: []) to the last measure of the first part.
#[cfg(test)]
pub fn add_blank_note_to_last_measure(
    yaml: &str,
    duration: &crate::mnx::Duration,
) -> Option<String> {
    let mut doc = serde_saphyr::from_str::<crate::mnx::MnxDocument>(yaml).ok()?;
    if !add_blank_note_to_last_measure_in_doc(&mut doc, duration) {
        return None;
    }
    serde_saphyr::to_string(&doc).ok()
}

#[cfg(test)]
pub fn insert_blank_note_after_tuplet_in_doc(
    doc: &mut crate::mnx::MnxDocument,
    event_idx: usize,
    base: &str,
) -> Option<usize> {
    insert_blank_note_after_tuplet_in_doc_part(doc, 0, event_idx, base)
}

pub fn insert_blank_note_after_tuplet_in_doc_part(
    doc: &mut crate::mnx::MnxDocument,
    part_idx: usize,
    event_idx: usize,
    base: &str,
) -> Option<usize> {
    let dur = crate::mnx::Duration {
        base: base.to_string(),
        dots: None,
        multiple: None,
    };
    insert_blank_note_with_duration_after_tuplet_in_doc_part(doc, part_idx, event_idx, &dur)
}

pub fn insert_blank_note_with_duration_after_tuplet_in_doc_part(
    doc: &mut crate::mnx::MnxDocument,
    part_idx: usize,
    event_idx: usize,
    dur: &crate::mnx::Duration,
) -> Option<usize> {
    let info = doc.find_event_tuplet_info_for_part(part_idx, event_idx)?;
    let tuplet_end = info.event_range.end;
    let paths = doc.get_flattened_event_paths_for_part(part_idx);
    let crate::mnx::AstPath::InTuplet(m_idx, s_idx, i_idx, _) = *paths.get(event_idx)? else {
        return None;
    };

    let seq = doc
        .parts
        .get_mut(part_idx)?
        .measures
        .get_mut(m_idx)?
        .sequences
        .get_mut(s_idx)?;
    seq.content.insert(
        i_idx + 1,
        crate::mnx::SequenceItem::Event(new_blank_event(dur.clone())),
    );
    Some(tuplet_end)
}

/// Appends a new blank note with duration `dur` inside the tuplet containing `event_idx`,
/// returning the flattened event index of the newly appended event.
pub fn append_blank_note_to_tuplet_in_doc_part(
    doc: &mut crate::mnx::MnxDocument,
    part_idx: usize,
    event_idx: usize,
    dur: &crate::mnx::Duration,
) -> Option<usize> {
    let info = doc.find_event_tuplet_info_for_part(part_idx, event_idx)?;
    let new_flat_idx = info.event_range.end;
    let paths = doc.get_flattened_event_paths_for_part(part_idx);
    let crate::mnx::AstPath::InTuplet(m_idx, s_idx, i_idx, _) = *paths.get(event_idx)? else {
        return None;
    };

    let item = doc
        .parts
        .get_mut(part_idx)?
        .measures
        .get_mut(m_idx)?
        .sequences
        .get_mut(s_idx)?
        .content
        .get_mut(i_idx)?;
    if let crate::mnx::SequenceItem::Tuplet(t) = item {
        t.content
            .push(crate::mnx::SequenceItem::Event(new_blank_event(
                dur.clone(),
            )));
        Some(new_flat_idx)
    } else {
        None
    }
}

/// If `event_idx` is an uncommitted trailing blank event at the end of a multi-event tuplet,
/// removes it from the tuplet and returns `true`.
pub fn remove_trailing_blank_in_tuplet_in_doc_part(
    doc: &mut crate::mnx::MnxDocument,
    part_idx: usize,
    event_idx: usize,
) -> bool {
    let paths = doc.get_flattened_event_paths_for_part(part_idx);
    let Some(&crate::mnx::AstPath::InTuplet(m_idx, s_idx, i_idx, t_idx)) = paths.get(event_idx)
    else {
        return false;
    };
    let Some(crate::mnx::SequenceItem::Tuplet(t)) = doc
        .parts
        .get_mut(part_idx)
        .and_then(|p| p.measures.get_mut(m_idx))
        .and_then(|m| m.sequences.get_mut(s_idx))
        .and_then(|s| s.content.get_mut(i_idx))
    else {
        return false;
    };
    if t.content.len() > 1 && t_idx + 1 == t.content.len() {
        let is_blank = matches!(
            t.content.get(t_idx),
            Some(crate::mnx::SequenceItem::Event(ev)) if ev.is_blank()
        );
        if is_blank {
            t.content.pop();
            return true;
        }
    }
    false
}

/// Returns `true` when `event_idx` belongs to an overfilled tuplet (`actual_inner > expected_inner`)
/// or an overfilled measure (`seq.total_beats() > expected_measure_beats`).
pub fn is_event_in_overfilled_container(
    doc: &crate::mnx::MnxDocument,
    part_idx: usize,
    event_idx: usize,
) -> bool {
    let paths = doc.get_flattened_event_paths_for_part(part_idx);
    let Some(&path) = paths.get(event_idx) else {
        return false;
    };
    match path {
        crate::mnx::AstPath::InTuplet(m_idx, s_idx, i_idx, _) => {
            let expected_measure_beats =
                crate::validate::get_time_signature_for_measure(doc, m_idx).expected_quarter_beats();
            let Some(seq) = doc
                .parts
                .get(part_idx)
                .and_then(|p| p.measures.get(m_idx))
                .and_then(|m| m.sequences.get(s_idx))
            else {
                return false;
            };
            let tuplet_overfilled = matches!(
                seq.content.get(i_idx),
                Some(crate::mnx::SequenceItem::Tuplet(t))
                    if t.actual_inner_beats() > t.expected_inner_beats() + 1e-4
            );
            tuplet_overfilled || seq.total_beats() > expected_measure_beats + 1e-4
        }
        crate::mnx::AstPath::TopLevel(m_idx, s_idx, _) => {
            let expected_measure_beats =
                crate::validate::get_time_signature_for_measure(doc, m_idx).expected_quarter_beats();
            doc.parts
                .get(part_idx)
                .and_then(|p| p.measures.get(m_idx))
                .and_then(|m| m.sequences.get(s_idx))
                .is_some_and(|seq| seq.total_beats() > expected_measure_beats + 1e-4)
        }
        crate::mnx::AstPath::InGrace(..) => false,
    }
}

/// If `event_idx` is a rest (or blank) inside an overfilled tuplet or an overfilled measure,
/// removes that excess rest duration (or shrinks a single oversized rest to capacity) and returns
/// `Some(cursor_ref_idx)` (where Backspace should step to `cursor_ref_idx.saturating_sub(1)`).
pub fn remove_excess_rest_event_in_doc_part(
    doc: &mut crate::mnx::MnxDocument,
    part_idx: usize,
    event_idx: usize,
) -> Option<usize> {
    let paths = doc.get_flattened_event_paths_for_part(part_idx);
    let path = *paths.get(event_idx)?;

    match path {
        crate::mnx::AstPath::InTuplet(m_idx, s_idx, i_idx, t_idx) => {
            let expected_measure_beats =
                crate::validate::get_time_signature_for_measure(doc, m_idx).expected_quarter_beats();
            let seq = doc
                .parts
                .get_mut(part_idx)?
                .measures
                .get_mut(m_idx)?
                .sequences
                .get_mut(s_idx)?;
            let measure_overfilled = seq.total_beats() > expected_measure_beats + 1e-4;
            let crate::mnx::SequenceItem::Tuplet(t) = seq.content.get_mut(i_idx)? else {
                return None;
            };
            let expected_inner = t.expected_inner_beats();
            let actual_inner = t.actual_inner_beats();
            if actual_inner <= expected_inner + 1e-4 && !measure_overfilled {
                return None;
            }
            let is_rest_or_blank = matches!(
                t.content.get(t_idx),
                Some(crate::mnx::SequenceItem::Event(ev)) if !ev.has_any_notes()
            );
            if !is_rest_or_blank {
                return None;
            }
            if t.content.len() > 1 {
                t.content.remove(t_idx);
                Some(event_idx)
            } else if actual_inner > expected_inner + 1e-4 {
                let fit_dur = crate::validate::fitting_duration_for_remaining_beats(
                    &t.inner.duration,
                    expected_inner,
                )?;
                if let Some(crate::mnx::SequenceItem::Event(ev)) = t.content.get_mut(0) {
                    ev.duration = fit_dur;
                    ev.rest = Some(crate::mnx::Rest {});
                }
                Some(event_idx + 1)
            } else if seq.content.len() > 1 {
                // Single-rest tuplet inside an overfilled measure: drop the excess tuplet rest
                seq.content.remove(i_idx);
                Some(event_idx)
            } else {
                None
            }
        }
        crate::mnx::AstPath::TopLevel(m_idx, s_idx, i_idx) => {
            let expected_measure_beats =
                crate::validate::get_time_signature_for_measure(doc, m_idx).expected_quarter_beats();
            let seq = doc
                .parts
                .get_mut(part_idx)?
                .measures
                .get_mut(m_idx)?
                .sequences
                .get_mut(s_idx)?;
            if seq.total_beats() <= expected_measure_beats + 1e-4 {
                return None;
            }
            let is_rest_or_blank = matches!(
                seq.content.get(i_idx),
                Some(crate::mnx::SequenceItem::Event(ev)) if !ev.has_any_notes()
            );
            if !is_rest_or_blank {
                return None;
            }
            if seq.content.len() > 1 {
                seq.content.remove(i_idx);
                Some(event_idx)
            } else {
                seq.content = make_rest_items_for_beats(expected_measure_beats);
                Some(event_idx + 1)
            }
        }
        crate::mnx::AstPath::InGrace(..) => None,
    }
}

#[cfg(test)]
pub fn insert_blank_note_after_tuplet(
    yaml: &str,
    event_idx: usize,
    base: &str,
) -> Option<(String, usize)> {
    let mut doc = serde_saphyr::from_str::<crate::mnx::MnxDocument>(yaml).ok()?;
    let tuplet_end = insert_blank_note_after_tuplet_in_doc(&mut doc, event_idx, base)?;
    let new_yaml = serde_saphyr::to_string(&doc).ok()?;
    Some((new_yaml, tuplet_end))
}

/// If the final event in the last measure is blank (notes: []), removes it from `doc`.
/// If it was the only event in that measure, removes the entire measure (and the corresponding global measure if applicable).
#[cfg(test)]
pub fn remove_last_blank_event_in_doc(doc: &mut crate::mnx::MnxDocument) -> bool {
    remove_last_blank_event_in_doc_part(doc, 0)
}

pub fn remove_last_blank_event_in_doc_part(
    doc: &mut crate::mnx::MnxDocument,
    part_idx: usize,
) -> bool {
    let Some(part) = doc.parts.get_mut(part_idx) else {
        return false;
    };
    if part.measures.is_empty() {
        return false;
    }

    let last_measure_idx = part.measures.len().saturating_sub(1);
    let measure = &mut part.measures[last_measure_idx];
    if measure.sequences.is_empty() {
        return false;
    }

    let seq = &mut measure.sequences[0];
    if seq.content.is_empty() {
        return false;
    }

    fn remove_last_blank(items: &mut Vec<crate::mnx::SequenceItem>) -> bool {
        if let Some(last_item) = items.last_mut() {
            match last_item {
                crate::mnx::SequenceItem::Event(e) => {
                    if !e.has_any_notes() {
                        items.pop();
                        return true;
                    }
                    return false;
                }
                crate::mnx::SequenceItem::Tuplet(t) => {
                    let removed = remove_last_blank(&mut t.content);
                    if t.content.is_empty() {
                        items.pop();
                    }
                    return removed;
                }
                crate::mnx::SequenceItem::Grace(g) => {
                    let removed = remove_last_blank(&mut g.content);
                    if g.content.is_empty() {
                        items.pop();
                    }
                    return removed;
                }
            }
        }
        false
    }

    if !remove_last_blank(&mut seq.content) {
        return false;
    }

    if seq.content.is_empty() {
        let other_parts_have_notes_in_last_measure = doc
            .parts
            .iter()
            .enumerate()
            .filter(|(idx, _)| *idx != part_idx)
            .any(|(_, p)| {
                p.measures
                    .get(last_measure_idx)
                    .map(|m| {
                        m.sequences
                            .iter()
                            .any(|s| s.events().any(|ev| ev.has_any_notes()))
                    })
                    .unwrap_or(false)
            });

        if other_parts_have_notes_in_last_measure {
            let expected_beats =
                crate::validate::get_time_signature_for_measure(doc, last_measure_idx)
                    .expected_quarter_beats();
            doc.parts[part_idx].measures[last_measure_idx].sequences[0].content =
                make_rest_items_for_beats(expected_beats);
        } else {
            for p in &mut doc.parts {
                if p.measures.len() > last_measure_idx {
                    p.measures.remove(last_measure_idx);
                }
            }
            if doc.global.measures.len() > last_measure_idx {
                doc.global.measures.remove(last_measure_idx);
            }
        }
    }
    true
}

/// Removes a trailing blank event at the end of `measure_idx` in `part_idx`.
/// If `measure_idx` is the last measure of `part_idx`, behaves identically to `remove_last_blank_event_in_doc_part`.
/// If `measure_idx` is an earlier measure, removes the trailing blank event if the measure has more than 1 event,
/// or restores the measure's default full-measure rest if `measure_idx > 0` and its single event is a blank note.
pub fn remove_blank_event_at_end_of_measure_in_doc_part(
    doc: &mut crate::mnx::MnxDocument,
    part_idx: usize,
    measure_idx: usize,
) -> bool {
    let Some(num_measures) = doc.parts.get(part_idx).map(|p| p.measures.len()) else {
        return false;
    };
    if num_measures == 0 || measure_idx >= num_measures {
        return false;
    }
    if measure_idx + 1 == num_measures {
        return remove_last_blank_event_in_doc_part(doc, part_idx);
    }

    let expected_beats =
        crate::validate::get_time_signature_for_measure(doc, measure_idx).expected_quarter_beats();

    let Some(seq) = doc
        .parts
        .get_mut(part_idx)
        .and_then(|p| p.measures.get_mut(measure_idx))
        .and_then(|m| m.sequences.first_mut())
    else {
        return false;
    };

    let ev_count = seq.event_count();
    if ev_count <= 1 {
        if measure_idx > 0
            && ev_count == 1
            && seq.events().next().map_or(false, |e| e.is_blank())
        {
            seq.content = make_rest_items_for_beats(expected_beats);
            return true;
        }
        return false;
    }

    fn remove_last_blank(items: &mut Vec<crate::mnx::SequenceItem>) -> bool {
        if let Some(last_item) = items.last_mut() {
            match last_item {
                crate::mnx::SequenceItem::Event(e) => {
                    if e.is_blank() {
                        items.pop();
                        return true;
                    }
                    return false;
                }
                crate::mnx::SequenceItem::Tuplet(t) => {
                    let removed = remove_last_blank(&mut t.content);
                    if t.content.is_empty() {
                        items.pop();
                    }
                    return removed;
                }
                crate::mnx::SequenceItem::Grace(g) => {
                    let removed = remove_last_blank(&mut g.content);
                    if g.content.is_empty() {
                        items.pop();
                    }
                    return removed;
                }
            }
        }
        false
    }

    remove_last_blank(&mut seq.content)
}

/// If the final event in the last measure is blank (notes: []), removes it from the YAML.
/// If it was the only event in that measure, removes the entire measure (and the corresponding global measure if applicable).
#[cfg(test)]
pub fn remove_last_blank_event(yaml: &str) -> Option<String> {
    let mut doc = serde_saphyr::from_str::<crate::mnx::MnxDocument>(yaml).ok()?;
    if !remove_last_blank_event_in_doc(&mut doc) {
        return None;
    }
    serde_saphyr::to_string(&doc).ok()
}

#[cfg(test)]
pub fn convert_rest_to_blank_in_doc(doc: &mut crate::mnx::MnxDocument, event_idx: usize) -> bool {
    convert_rest_to_blank_in_doc_part(doc, 0, event_idx)
}

pub fn convert_rest_to_blank_in_doc_part(
    doc: &mut crate::mnx::MnxDocument,
    part_idx: usize,
    event_idx: usize,
) -> bool {
    let paths = doc.get_flattened_event_paths_for_part(part_idx);
    let Some(&path) = paths.get(event_idx) else {
        return false;
    };
    let Some(ev) = doc.get_event_mut_at_part_path(part_idx, path) else {
        return false;
    };
    if ev.rest.is_none() {
        return false;
    }
    ev.rest = None;
    true
}

#[cfg(test)]
pub fn convert_rest_to_blank(yaml: &str, event_idx: usize) -> Option<String> {
    let mut doc = serde_saphyr::from_str::<crate::mnx::MnxDocument>(yaml).ok()?;
    if !convert_rest_to_blank_in_doc(&mut doc, event_idx) {
        return None;
    }
    serde_saphyr::to_string(&doc).ok()
}

#[cfg(test)]
pub fn convert_event_to_rest_in_doc(doc: &mut crate::mnx::MnxDocument, event_idx: usize) -> bool {
    convert_event_to_rest_in_doc_part(doc, 0, event_idx)
}

pub fn convert_event_to_rest_in_doc_part(
    doc: &mut crate::mnx::MnxDocument,
    part_idx: usize,
    event_idx: usize,
) -> bool {
    let paths = doc.get_flattened_event_paths_for_part(part_idx);
    let Some(&path) = paths.get(event_idx) else {
        return false;
    };
    let Some(ev) = doc.get_event_mut_at_part_path(part_idx, path) else {
        return false;
    };
    if ev.rest.is_some() && !ev.has_any_notes() {
        return false;
    }
    ev.notes.clear();
    ev.kit_notes.clear();
    ev.rest = Some(crate::mnx::Rest {});
    true
}

#[cfg(test)]
pub fn convert_event_to_rest(yaml: &str, event_idx: usize) -> Option<String> {
    let mut doc = serde_saphyr::from_str::<crate::mnx::MnxDocument>(yaml).ok()?;
    if !convert_event_to_rest_in_doc(&mut doc, event_idx) {
        return None;
    }
    serde_saphyr::to_string(&doc).ok()
}

#[cfg(test)]
pub fn create_tuplet_in_doc(
    doc: &mut crate::mnx::MnxDocument,
    event_idx: usize,
    inner_multiple: u32,
    outer_multiple: u32,
    base: &str,
) -> bool {
    create_tuplet_in_doc_part(doc, 0, event_idx, inner_multiple, outer_multiple, base)
}

pub fn create_tuplet_in_doc_part(
    doc: &mut crate::mnx::MnxDocument,
    part_idx: usize,
    event_idx: usize,
    inner_multiple: u32,
    outer_multiple: u32,
    base: &str,
) -> bool {
    let paths = doc.get_flattened_event_paths_for_part(part_idx);
    let Some(&crate::mnx::AstPath::TopLevel(m_idx, s_idx, i_idx)) = paths.get(event_idx) else {
        return false;
    };

    let Some(seq) = doc
        .parts
        .get_mut(part_idx)
        .and_then(|p| p.measures.get_mut(m_idx))
        .and_then(|m| m.sequences.get_mut(s_idx))
    else {
        return false;
    };

    let Some(item) = seq.content.get_mut(i_idx) else {
        return false;
    };
    let crate::mnx::SequenceItem::Event(mut ev) = item.clone() else {
        return false;
    };

    let base_dur = crate::mnx::Duration {
        base: base.to_string(),
        dots: None,
        multiple: None,
    };
    ev.duration = base_dur.clone();

    let mut content = Vec::with_capacity(inner_multiple as usize);
    content.push(crate::mnx::SequenceItem::Event(ev));
    for _ in 1..inner_multiple {
        content.push(crate::mnx::SequenceItem::Event(new_rest_event(
            base_dur.clone(),
        )));
    }

    *item = crate::mnx::SequenceItem::Tuplet(crate::mnx::Tuplet {
        item_type: Some("tuplet".to_string()),
        inner: crate::mnx::TupletDuration {
            duration: base_dur.clone(),
            multiple: inner_multiple,
        },
        outer: crate::mnx::TupletDuration {
            duration: base_dur,
            multiple: outer_multiple,
        },
        content,
    });
    true
}

#[cfg(test)]
pub fn create_tuplet_in_yaml(
    yaml: &str,
    event_idx: usize,
    inner_multiple: u32,
    outer_multiple: u32,
    base: &str,
) -> Option<String> {
    let mut doc = serde_saphyr::from_str::<crate::mnx::MnxDocument>(yaml).ok()?;
    if !create_tuplet_in_doc(&mut doc, event_idx, inner_multiple, outer_multiple, base) {
        return None;
    }
    serde_saphyr::to_string(&doc).ok()
}

#[cfg(test)]
pub fn remove_tuplet_in_doc(doc: &mut crate::mnx::MnxDocument, event_idx: usize) -> bool {
    remove_tuplet_in_doc_part(doc, 0, event_idx)
}

pub fn remove_tuplet_in_doc_part(
    doc: &mut crate::mnx::MnxDocument,
    part_idx: usize,
    event_idx: usize,
) -> bool {
    if doc.find_event_tuplet_info_for_part(part_idx, event_idx).is_none() {
        return false;
    }
    let paths = doc.get_flattened_event_paths_for_part(part_idx);
    let Some(&crate::mnx::AstPath::InTuplet(m_idx, s_idx, i_idx, _)) = paths.get(event_idx) else {
        return false;
    };

    let Some(seq) = doc
        .parts
        .get_mut(part_idx)
        .and_then(|p| p.measures.get_mut(m_idx))
        .and_then(|m| m.sequences.get_mut(s_idx))
    else {
        return false;
    };

    if let crate::mnx::SequenceItem::Tuplet(tuplet) = seq.content.remove(i_idx) {
        seq.content.splice(i_idx..i_idx, tuplet.content);
        true
    } else {
        false
    }
}

#[cfg(test)]
pub fn remove_tuplet_in_yaml(yaml: &str, event_idx: usize) -> Option<String> {
    let mut doc = serde_saphyr::from_str::<crate::mnx::MnxDocument>(yaml).ok()?;
    if !remove_tuplet_in_doc(&mut doc, event_idx) {
        return None;
    }
    serde_saphyr::to_string(&doc).ok()
}

#[cfg(test)]
pub fn fill_tuplet_rests_and_add_blank_in_doc(
    doc: &mut crate::mnx::MnxDocument,
    event_idx: usize,
) -> Option<usize> {
    fill_tuplet_rests_and_add_blank_in_doc_part(doc, 0, event_idx)
}

pub fn fill_tuplet_rests_and_add_blank_in_doc_part(
    doc: &mut crate::mnx::MnxDocument,
    part_idx: usize,
    event_idx: usize,
) -> Option<usize> {
    let info = doc.find_event_tuplet_info_for_part(part_idx, event_idx)?;
    let tuplet_end = info.event_range.end;
    let outer_base = info.tuplet.outer.duration.base.clone();

    let paths = doc.get_flattened_event_paths_for_part(part_idx);
    let crate::mnx::AstPath::InTuplet(m_idx, s_idx, i_idx, _) = *paths.get(event_idx)? else {
        return None;
    };

    let cur_is_blank = doc
        .get_event_at_part_path(part_idx, paths[event_idx])
        .map(|e| e.notes.is_empty() && e.rest.is_none())
        .unwrap_or(false);

    let convert_start = if cur_is_blank {
        event_idx
    } else {
        event_idx + 1
    };

    for idx in convert_start..tuplet_end {
        if let Some(ev) = doc.get_event_mut_at_part_path(part_idx, paths[idx]) {
            ev.notes.clear();
            ev.rest = Some(crate::mnx::Rest {});
        }
    }

    let outer_dur = crate::mnx::Duration {
        base: outer_base,
        dots: None,
        multiple: None,
    };

    let part_measures_len = doc.parts.get(part_idx)?.measures.len();
    let is_last_measure = m_idx == part_measures_len.saturating_sub(1);
    let seq_items_len = doc.parts[part_idx].measures[m_idx]
        .sequences
        .get(s_idx)
        .map(|s| s.content.len())
        .unwrap_or(0);
    let is_last_item_in_measure = i_idx + 1 == seq_items_len;

    let dur_beats = crate::validate::duration_to_quarter_beats(&outer_dur);
    let max_beats =
        crate::validate::get_time_signature_for_measure(doc, m_idx).expected_quarter_beats();
    let seq_beats = doc.parts[part_idx].measures[m_idx]
        .sequences
        .get(s_idx)
        .map(|s| s.total_beats())
        .unwrap_or(0.0);

    if is_last_measure && is_last_item_in_measure && (seq_beats + dur_beats > max_beats + 1e-4) {
        if add_measure_to_doc_part(doc, part_idx, &outer_dur) {
            let new_total = doc.parts[part_idx].event_count();
            return Some(new_total.saturating_sub(1));
        }
        return None;
    }

    doc.parts[part_idx].measures[m_idx].sequences[s_idx]
        .content
        .insert(
            i_idx + 1,
            crate::mnx::SequenceItem::Event(new_blank_event(outer_dur)),
        );

    Some(tuplet_end)
}

#[cfg(test)]
pub fn fill_tuplet_rests_and_add_blank(yaml: &str, event_idx: usize) -> Option<(String, usize)> {
    let mut doc = serde_saphyr::from_str::<crate::mnx::MnxDocument>(yaml).ok()?;
    let target_idx = fill_tuplet_rests_and_add_blank_in_doc(&mut doc, event_idx)?;
    let new_yaml = serde_saphyr::to_string(&doc).ok()?;
    Some((new_yaml, target_idx))
}

#[cfg(test)]
mod tuplet_delete_tests {
    use super::*;

    #[test]
    fn test_remove_last_blank_tuplet_removes_tuplet() {
        let yaml = r#"
mnx:
  version: 1
global:
  measures:
    - time: { count: 4, unit: 4 }
parts:
  - measures:
      - sequences:
          - content:
              - duration: { base: quarter }
                notes: []
              - type: tuplet
                inner:
                  duration: { base: quarter }
                  multiple: 3
                outer:
                  duration: { base: quarter }
                  multiple: 2
                content:
                  - duration: { base: quarter }
                    notes: []
"#;

        let res = remove_last_blank_event(yaml).unwrap();
        // Since there is a quarter note before, the tuplet is removed but the measure stays
        assert!(!res.contains("tuplet"));
        assert!(res.contains("duration: {base: quarter}"));
    }
}

#[cfg(test)]
pub fn set_note_bend_in_doc(
    doc: &mut crate::mnx::MnxDocument,
    event_idx: usize,
    string_val: u8,
    bend_str: &str,
) -> bool {
    set_note_bend_in_doc_part(doc, 0, event_idx, string_val, bend_str)
}

pub fn set_note_bend_in_doc_part(
    doc: &mut crate::mnx::MnxDocument,
    part_idx: usize,
    event_idx: usize,
    string_val: u8,
    bend_str: &str,
) -> bool {
    let paths = doc.get_flattened_event_paths_for_part(part_idx);
    let Some(&path) = paths.get(event_idx) else {
        return false;
    };
    let Some(ev) = doc.get_event_mut_at_part_path(part_idx, path) else {
        return false;
    };
    let target_note = if let Some(idx) = ev.notes.iter().position(|n| n.string == Some(string_val))
    {
        ev.notes.get_mut(idx)
    } else {
        ev.notes.first_mut()
    };
    if let Some(note) = target_note {
        note.bend = if bend_str.is_empty() {
            None
        } else {
            Some(bend_str.to_string())
        };
        true
    } else {
        false
    }
}

#[cfg(test)]
pub fn set_note_bend_in_yaml(
    yaml: &str,
    event_idx: usize,
    string_val: u8,
    bend_str: &str,
) -> String {
    let Ok(mut doc) = serde_saphyr::from_str::<crate::mnx::MnxDocument>(yaml) else {
        return yaml.to_string();
    };
    if !set_note_bend_in_doc(&mut doc, event_idx, string_val, bend_str) {
        return yaml.to_string();
    }
    serde_saphyr::to_string(&doc).unwrap_or_else(|_| yaml.to_string())
}

pub fn set_global_measure_property_in_doc(
    doc: &mut crate::mnx::MnxDocument,
    target_m_idx: usize,
    prop_name: &str,
    prop_value: &str,
) {
    while doc.global.measures.len() <= target_m_idx {
        if doc.global.measures.is_empty() {
            doc.global.measures.push(crate::mnx::GlobalMeasure {
                time: Some(crate::mnx::TimeSignature { count: 4, unit: 4 }),
                ..Default::default()
            });
        } else {
            doc.global
                .measures
                .push(crate::mnx::GlobalMeasure::default());
        }
    }
    let gm = &mut doc.global.measures[target_m_idx];
    match prop_name {
        "repeatStart" => {
            gm.repeat_start = if prop_value.trim().is_empty() {
                None
            } else {
                Some(crate::mnx::RepeatStart {})
            };
        }
        "repeatEnd" => {
            gm.repeat_end = if prop_value.trim().is_empty() {
                None
            } else {
                serde_saphyr::from_str::<crate::mnx::RepeatEnd>(prop_value)
                    .ok()
                    .or(Some(crate::mnx::RepeatEnd { times: 2 }))
            };
        }
        "barline" => {
            gm.barline = if prop_value.trim().is_empty() {
                None
            } else {
                serde_saphyr::from_str::<crate::mnx::Barline>(prop_value).ok()
            };
        }
        "ending" => {
            gm.ending = if prop_value.trim().is_empty() {
                None
            } else {
                serde_saphyr::from_str::<crate::mnx::Ending>(prop_value).ok()
            };
        }
        "systemBreak" => {
            gm.system_break = if prop_value.trim() == "true" {
                Some(true)
            } else {
                None
            };
        }
        "pageBreak" => {
            gm.page_break = if prop_value.trim() == "true" {
                Some(true)
            } else {
                None
            };
        }
        "number" => {
            gm.number = prop_value.trim().parse::<u32>().ok();
        }
        _ => {}
    }
}

#[cfg(test)]
pub fn set_global_measure_property(
    yaml: &str,
    target_m_idx: usize,
    prop_name: &str,
    prop_value: &str,
) -> String {
    let Ok(mut doc) = serde_saphyr::from_str::<crate::mnx::MnxDocument>(yaml) else {
        return yaml.to_string();
    };
    set_global_measure_property_in_doc(&mut doc, target_m_idx, prop_name, prop_value);
    serde_saphyr::to_string(&doc).unwrap_or_else(|_| yaml.to_string())
}

#[cfg(test)]
pub fn insert_grace_before_in_doc(doc: &mut crate::mnx::MnxDocument, event_idx: usize) -> bool {
    insert_grace_before_in_doc_part(doc, 0, event_idx)
}

pub fn insert_grace_before_in_doc_part(
    doc: &mut crate::mnx::MnxDocument,
    part_idx: usize,
    event_idx: usize,
) -> bool {
    if doc.find_event_grace_info_for_part(part_idx, event_idx).is_some() {
        return false;
    }
    if event_idx > 0 {
        if let Some(prev_info) = doc.find_event_grace_info_for_part(part_idx, event_idx - 1) {
            if prev_info.event_range.end == event_idx {
                return false;
            }
        }
    }

    let paths = doc.get_flattened_event_paths_for_part(part_idx);
    let Some(&crate::mnx::AstPath::TopLevel(m_idx, s_idx, i_idx)) = paths.get(event_idx) else {
        return false;
    };

    let grace_dur = crate::mnx::Duration {
        base: "eighth".to_string(),
        dots: None,
        multiple: None,
    };
    let grace = crate::mnx::Grace {
        item_type: "grace".to_string(),
        content: vec![crate::mnx::SequenceItem::Event(new_rest_event(grace_dur))],
    };

    let Some(part) = doc.parts.get_mut(part_idx) else {
        return false;
    };
    let Some(measure) = part.measures.get_mut(m_idx) else {
        return false;
    };
    let Some(seq) = measure.sequences.get_mut(s_idx) else {
        return false;
    };
    seq.content
        .insert(i_idx, crate::mnx::SequenceItem::Grace(grace));
    true
}

#[cfg(test)]
pub fn insert_grace_before_in_yaml(yaml: &str, event_idx: usize) -> Option<String> {
    let mut doc = serde_saphyr::from_str::<crate::mnx::MnxDocument>(yaml).ok()?;
    if !insert_grace_before_in_doc(&mut doc, event_idx) {
        return None;
    }
    serde_saphyr::to_string(&doc).ok()
}

#[cfg(test)]
pub fn append_blank_note_to_grace_block_in_doc(
    doc: &mut crate::mnx::MnxDocument,
    e_idx: usize,
) -> bool {
    append_blank_note_to_grace_block_in_doc_part(doc, 0, e_idx)
}

pub fn append_blank_note_to_grace_block_in_doc_part(
    doc: &mut crate::mnx::MnxDocument,
    part_idx: usize,
    e_idx: usize,
) -> bool {
    if doc.find_event_grace_info_for_part(part_idx, e_idx).is_none() {
        return false;
    }
    let paths = doc.get_flattened_event_paths_for_part(part_idx);
    let Some(&crate::mnx::AstPath::InGrace(m_idx, s_idx, i_idx, _)) = paths.get(e_idx) else {
        return false;
    };

    let grace_dur = crate::mnx::Duration {
        base: "eighth".to_string(),
        dots: None,
        multiple: None,
    };
    if let Some(crate::mnx::SequenceItem::Grace(g)) = doc
        .parts
        .get_mut(part_idx)
        .and_then(|p| p.measures.get_mut(m_idx))
        .and_then(|m| m.sequences.get_mut(s_idx))
        .and_then(|s| s.content.get_mut(i_idx))
    {
        g.content
            .push(crate::mnx::SequenceItem::Event(new_rest_event(grace_dur)));
        true
    } else {
        false
    }
}

#[cfg(test)]
pub fn append_blank_note_to_grace_block_in_yaml(yaml: &str, e_idx: usize) -> Option<String> {
    let mut doc = serde_saphyr::from_str::<crate::mnx::MnxDocument>(yaml).ok()?;
    if !append_blank_note_to_grace_block_in_doc(&mut doc, e_idx) {
        return None;
    }
    serde_saphyr::to_string(&doc).ok()
}

#[cfg(test)]
pub fn set_event_text_markings_in_doc(
    doc: &mut crate::mnx::MnxDocument,
    event_idx: usize,
    markings: Vec<crate::mnx::TextMarking>,
) -> bool {
    set_event_text_markings_in_doc_part(doc, 0, event_idx, markings)
}

pub fn set_event_text_markings_in_doc_part(
    doc: &mut crate::mnx::MnxDocument,
    part_idx: usize,
    event_idx: usize,
    markings: Vec<crate::mnx::TextMarking>,
) -> bool {
    let paths = doc.get_flattened_event_paths_for_part(part_idx);
    let Some(&path) = paths.get(event_idx) else {
        return false;
    };
    let Some(ev) = doc.get_event_mut_at_part_path(part_idx, path) else {
        return false;
    };
    ev.text_markings = markings
        .into_iter()
        .filter(|m| !m.text.trim().is_empty())
        .collect();
    true
}

#[cfg(test)]
pub fn set_event_text_markings_in_yaml(
    yaml: &str,
    event_idx: usize,
    markings: Vec<crate::mnx::TextMarking>,
) -> Option<String> {
    let mut doc = serde_saphyr::from_str::<crate::mnx::MnxDocument>(yaml).ok()?;
    if !set_event_text_markings_in_doc(&mut doc, event_idx, markings) {
        return None;
    }
    serde_saphyr::to_string(&doc).ok()
}

