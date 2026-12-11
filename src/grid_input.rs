//! Grid Controller MIDI Input Engine & 4-Corner Calibration
//!
//! Supports up to 4 simultaneous MIDI input ports for grid controllers (Launchpad, LinnStrument,
//! Lumatone, Push, Deluge, etc.), 4-corner pad calibration (`upper_left`, `lower_left`,
//! `upper_right`, `lower_right`), on-the-fly `fret_offset` per controller, and live pad state
//! tracking with a 500ms release latch for Grid Controller Input Mode.

use crate::midi::MidiPortInfo;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const MAX_GRID_CONTROLLERS: usize = 4;
pub const GRID_RELEASE_LATCH_MS: u64 = 500;

/// Discover available MIDI input ports on the system.
pub fn get_midi_input_ports() -> Vec<MidiPortInfo> {
    match midir::MidiInput::new("guitab_grid_probe") {
        Ok(midi_in) => {
            let mut ports = Vec::new();
            for (idx, p) in midi_in.ports().iter().enumerate() {
                let name = midi_in
                    .port_name(p)
                    .unwrap_or_else(|_| format!("Input Port {}", idx));
                ports.push(MidiPortInfo { id: idx, name });
            }
            ports
        }
        Err(_) => Vec::new(),
    }
}

/// 4-Corner calibration data for a grid controller.
///
/// The user presses:
/// 1. `upper_left`  -> Top string (String 1), leftmost column (column 0)
/// 2. `lower_left`  -> Bottom physical row, leftmost column (column 0)
/// 3. `upper_right` -> Top string (String 1), rightmost column
/// 4. `lower_right` -> Bottom physical row, rightmost column
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GridCalibration {
    pub upper_left: u8,
    pub lower_left: u8,
    pub upper_right: u8,
    pub lower_right: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub num_rows: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub num_cols: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_stride: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub col_stride: Option<i32>,
}

impl Default for GridCalibration {
    fn default() -> Self {
        // Default 6-row x 8-col grid starting at note 36 (Launchpad / standard drum/grid layout:
        // upper_left = 76 (row 0), lower_left = 36 (row 5 for 6 strings), col stride = +1, row stride = -8)
        Self::new_corners(76, 36, 83, 43)
    }
}

impl GridCalibration {
    /// Creates a new calibration from the 4 corner MIDI notes, automatically
    /// inferring the physical `(row_stride, col_stride, num_rows, num_cols)`.
    pub fn new_corners(upper_left: u8, lower_left: u8, upper_right: u8, lower_right: u8) -> Self {
        let mut cal = Self {
            upper_left,
            lower_left,
            upper_right,
            lower_right,
            num_rows: None,
            num_cols: None,
            row_stride: None,
            col_stride: None,
        };
        if let Some((r_stride, c_stride, n_rows, n_cols)) = cal.infer_physical_axes() {
            cal.row_stride = Some(r_stride);
            cal.col_stride = Some(c_stride);
            cal.num_rows = Some(n_rows);
            cal.num_cols = Some(n_cols);
        }
        cal
    }

    /// Solves the 2D affine grid parameters `(row_stride, col_stride, num_rows, num_cols)`
    /// for the physical grid controller hardware.
    ///
    /// This is an intrinsic property of the physical controller and is invariant to the
    /// number of strings on any specific instrument or score.
    pub fn solve_axes(&self) -> Option<(i32, i32, u8, u8)> {
        if let (Some(rs), Some(cs), Some(nr), Some(nc)) =
            (self.row_stride, self.col_stride, self.num_rows, self.num_cols)
        {
            return Some((rs, cs, nr, nc));
        }
        self.infer_physical_axes()
    }

    /// Infers the physical `(row_stride, col_stride, num_rows, num_cols)` from the 4 corners.
    pub fn infer_physical_axes(&self) -> Option<(i32, i32, u8, u8)> {
        let ul = self.upper_left as i32;
        let ll = self.lower_left as i32;
        let ur = self.upper_right as i32;
        let _lr = self.lower_right as i32;

        let d_down = ll - ul;
        let d_right = ur - ul;

        if d_down == 0 && d_right == 0 {
            return None;
        }

        // 1. Column stride & count inference:
        // On grid controllers, adjacent columns are almost universally chromatic (+/-1)
        // or small uniform strides (e.g. whole tones +/-2).
        let (col_stride, num_cols) = if d_right == 0 {
            (1, 1)
        } else if d_right.abs() <= 32 {
            (d_right.signum(), (d_right.abs() + 1) as u8)
        } else {
            let candidates = [1, 2, 3, 4, 5, 8, 10, 12, 16];
            let mut found = (d_right.signum(), (d_right.abs() + 1).min(32) as u8);
            for &step in &candidates {
                if d_right.abs() >= step && d_right % step == 0 {
                    let gaps = d_right.abs() / step;
                    if (1..=32).contains(&gaps) {
                        found = (d_right.signum() * step, (gaps + 1) as u8);
                        break;
                    }
                }
            }
            found
        };

        // 2. Row stride & count inference:
        let (row_stride, num_rows) = if d_down == 0 {
            (1, 1)
        } else {
            // First: check 7 gaps (8 rows) — overwhelmingly the dominant physical hardware
            // height for grid controllers (Launchpad, Push, LinnStrument, APC, and 8-row x 9-col grids).
            let step_7 = (d_down / 7).abs();
            if d_down % 7 == 0 && [10, 8, 9, 5, 4, 12, 16, 1, 2, 3, 6, 7].contains(&step_7) {
                (d_down / 7, 8u8)
            } else {
                // Check candidate row strides:
                let candidates = [8, 10, 9, 5, 12, 16, 4, 3, 2, 1, 7, 6];
                let mut found = (d_down, 2u8);
                for &step in &candidates {
                    if d_down.abs() >= step && d_down % step == 0 {
                        let gaps = d_down.abs() / step;
                        if (1..=24).contains(&gaps) {
                            found = (d_down.signum() * step, (gaps + 1) as u8);
                            break;
                        }
                    }
                }
                found
            }
        };

        Some((row_stride, col_stride, num_rows, num_cols))
    }

    /// Maps a raw MIDI note number to `(string_1_indexed, fret_column_0_indexed)`
    /// using this calibration. Returns `None` if the note does not land on the calibrated grid
    /// or falls on a bottom row truncated beyond `target_num_strings`.
    pub fn map_note(&self, note: u8, target_num_strings: u8) -> Option<(u8, i32)> {
        let (row_stride, col_stride, num_rows, num_cols) = self.solve_axes()?;
        let delta = (note as i32) - (self.upper_left as i32);

        // Search all valid `(row, col)` in `0..num_rows` x `0..num_cols`
        for r in 0..(num_rows as i32) {
            for c in 0..(num_cols as i32) {
                if r * row_stride + c * col_stride == delta {
                    let string_num = (r + 1) as u8;
                    if string_num >= 1 && string_num <= target_num_strings {
                        return Some((string_num, c));
                    } else {
                        // Any row beyond target_num_strings is truncated and unmapped
                        return None;
                    }
                }
            }
        }
        None
    }
}

/// Interactive 4-corner calibration step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalibrationStep {
    UpperLeft,
    LowerLeft,
    UpperRight,
    LowerRight,
}

impl CalibrationStep {
    pub fn prompt_text(self) -> &'static str {
        match self {
            CalibrationStep::UpperLeft => "Step 1/4: Press the UPPER-LEFT pad (Top row, leftmost column)",
            CalibrationStep::LowerLeft => "Step 2/4: Press the LOWER-LEFT pad (Bottom row, leftmost column)",
            CalibrationStep::UpperRight => "Step 3/4: Press the UPPER-RIGHT pad (Top row, rightmost column)",
            CalibrationStep::LowerRight => "Step 4/4: Press the LOWER-RIGHT pad (Bottom row, rightmost column)",
        }
    }
}

/// Path to user's saved grid controller calibrations (`~/.config/guitab/grid_controllers.yaml` or `%APPDATA%/guitab/grid_controllers.yaml`).
pub fn user_grid_controllers_file_path() -> Option<PathBuf> {
    if let Ok(home) = std::env::var("HOME") {
        let dir = Path::new(&home).join(".config").join("guitab");
        return Some(dir.join("grid_controllers.yaml"));
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        let dir = Path::new(&appdata).join("guitab");
        return Some(dir.join("grid_controllers.yaml"));
    }
    None
}

/// Parses a YAML string mapping device names to `GridCalibration`.
pub fn parse_grid_calibrations_from_yaml(content: &str) -> Result<BTreeMap<String, GridCalibration>, String> {
    serde_saphyr::from_str(content).map_err(|e| format!("Failed to parse grid calibrations YAML: {}", e))
}

/// Serializes a map of device names to `GridCalibration` as YAML.
pub fn serialize_grid_calibrations_to_yaml(calibrations: &BTreeMap<String, GridCalibration>) -> Result<String, String> {
    serde_saphyr::to_string(calibrations).map_err(|e| format!("Failed to serialize grid calibrations to YAML: {}", e))
}

/// Loads all saved grid calibrations from `~/.config/guitab/grid_controllers.yaml`.
pub fn load_saved_grid_calibrations() -> BTreeMap<String, GridCalibration> {
    if cfg!(test) {
        return BTreeMap::new();
    }
    if let Some(path) = user_grid_controllers_file_path() {
        if let Ok(content) = std::fs::read_to_string(&path) {
            if let Ok(map) = parse_grid_calibrations_from_yaml(&content) {
                return map;
            }
        }
    }
    BTreeMap::new()
}

/// Saves or updates the calibration for a device name in `~/.config/guitab/grid_controllers.yaml`.
pub fn save_grid_calibration_for_device(device_name: &str, cal: &GridCalibration) -> Result<(), String> {
    if cfg!(test) || device_name.trim().is_empty() {
        return Ok(());
    }
    if let Some(path) = user_grid_controllers_file_path() {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut map = load_saved_grid_calibrations();
        map.insert(device_name.trim().to_string(), *cal);
        let yaml_str = serialize_grid_calibrations_to_yaml(&map)?;
        crate::rebar::atomic_write_file(&path, yaml_str.as_bytes())
            .map_err(|e| format!("Failed to write grid_controllers.yaml: {}", e))?;
        Ok(())
    } else {
        Err("Unable to determine user config directory".to_string())
    }
}

/// Finds a saved calibration for a device name (exact match or case-insensitive substring match).
pub fn find_saved_calibration(
    device_name: &str,
    saved: &BTreeMap<String, GridCalibration>,
) -> Option<GridCalibration> {
    let clean = device_name.trim();
    if clean.is_empty() {
        return None;
    }
    if let Some(cal) = saved.get(clean) {
        return Some(*cal);
    }
    let clean_lower = clean.to_lowercase();
    for (k, cal) in saved {
        let k_lower = k.to_lowercase();
        if k_lower == clean_lower || k_lower.contains(&clean_lower) || clean_lower.contains(&k_lower) {
            return Some(*cal);
        }
    }
    None
}

/// Persisted configuration for a single Grid Controller slot (0..4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GridControllerSlotConfig {
    pub enabled: bool,
    pub port_name: Option<String>,
    pub fret_offset: i32,
    pub calibration: GridCalibration,
    #[serde(default)]
    pub is_calibrated: bool,
}

impl Default for GridControllerSlotConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            port_name: None,
            fret_offset: 0,
            calibration: GridCalibration::default(),
            is_calibrated: false,
        }
    }
}

/// Incoming event from any connected MIDI grid controller thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridMidiEvent {
    pub slot_idx: usize,
    pub note: u8,
    pub is_note_on: bool,
    pub velocity: u8,
}

/// Event emitted in "Just Play" mode to forward a played string/fret to MIDI output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridLivePlayEvent {
    pub string: u8,
    pub fret: i32,
    pub is_note_on: bool,
    pub velocity: u8,
}

/// Thread-safe configuration and active note tracking for live "Just Play" mode,
/// allowing incoming grid controller events to immediately dispatch to MIDI out
/// on the audio/MIDI callback thread without waiting for UI ticks or window focus.
#[derive(Default)]
pub struct GridLivePlayState {
    pub just_play_mode: bool,
    pub port_index: Option<usize>,
    pub num_strings: u8,
    pub is_percussion: bool,
    pub percussion_channel: u8,
    /// line_number (1-based) -> (primary_sound, symbol_sounds)
    pub percussion_lines: HashMap<u8, (u8, Vec<u8>)>,
    pub is_mpe: bool,
    pub pb_range: u8,
    pub string_channel_map: HashMap<u8, u8>,
    pub freq_table: Option<crate::tuning_table::FretboardFrequencyTable>,
    pub part_copy: Option<crate::mnx::Part>,
    pub slots: [GridControllerSlotConfig; MAX_GRID_CONTROLLERS],
    /// Track currently sounding notes: (slot_idx, pad_note) -> (port_index, channel, key)
    pub active_notes: HashMap<(usize, u8), (usize, midly::num::u4, midly::num::u7)>,
    /// Track currently sounding synth strings: (slot_idx, pad_note) -> string_num
    pub active_synth_strings: HashMap<(usize, u8), u8>,
    /// Stack of currently held notes per string for voice stealing: string (1-based) -> Vec<(slot_idx, pad_note, freq_hz, velocity)>
    pub string_held_notes: HashMap<u8, Vec<(usize, u8, f64, f32)>>,
    pub connections: Option<Arc<Mutex<Vec<crate::midi::CachedMidiConnection>>>>,
    pub synth_sender: Option<crate::synth::SynthSender>,
}

impl GridLivePlayState {
    pub fn handle_midi_event(
        &mut self,
        slot_idx: usize,
        status: u8,
        note: u8,
        velocity: u8,
    ) -> bool {
        let is_note_on = status == 0x90 && velocity > 0;
        let is_note_off = status == 0x80 || (status == 0x90 && velocity == 0);
        if !is_note_on && !is_note_off {
            return false;
        }

        let Some(slot) = self.slots.get(slot_idx) else {
            return false;
        };
        if (!slot.enabled && !cfg!(test)) || !slot.is_calibrated {
            return false;
        }

        if self.port_index.is_none() && self.synth_sender.is_none() {
            return false;
        }

        if is_note_on {
            let Some((string_num, col)) = slot.calibration.map_note(note, self.num_strings) else {
                return false;
            };
            let fret = (col + slot.fret_offset).max(0);

            if self.is_percussion {
                let channel = midly::num::u4::from(self.percussion_channel.saturating_sub(1).min(15));
                let sound_opt = if fret <= 0 {
                    self.percussion_lines
                        .get(&string_num)
                        .map(|(p, _)| *p)
                } else {
                    let map_idx = (fret - 1) as usize;
                    self.percussion_lines
                        .get(&string_num)
                        .and_then(|(_, syms)| syms.get(map_idx).copied())
                };
                // Leave unmapped grid pads blank (no Note-On / no fallback snare)
                let Some(sound) = sound_opt else {
                    return true;
                };
                let key = midly::num::u7::from(sound.min(127));
                let vel = midly::num::u7::from(velocity.clamp(1, 127));

                if let Some(tx) = &self.synth_sender {
                    tx.send(crate::synth::SynthCommand::TriggerDrum {
                        gm_drum_note: sound.min(127),
                        velocity: (velocity as f32 / 127.0).clamp(0.05, 1.0),
                    });
                }

                if let Some(port_idx) = self.port_index {
                    self.send_raw_note_on(port_idx, channel, key, vel, None, false, 1, 2);
                    self.active_notes.insert((slot_idx, note), (port_idx, channel, key));
                }
                return true;
            } else {
                let default_ch = if self.is_mpe {
                    string_num + 1
                } else {
                    string_num
                };
                let ch_1_based = self
                    .string_channel_map
                    .get(&string_num)
                    .copied()
                    .unwrap_or(default_ch);
                let ch_0_based = (ch_1_based.saturating_sub(1)) % 16;
                let channel = midly::num::u4::from(ch_0_based);

                if let (Some(freq_table), Some(part)) = (&self.freq_table, &self.part_copy) {
                    if let Some(hz) = freq_table.string_fret_to_frequency_hz(part, string_num, fret) {
                        let vel_f32 = (velocity as f32 / 127.0).clamp(0.05, 1.0);
                        if let Some(tx) = &self.synth_sender {
                            tx.send(crate::synth::SynthCommand::TriggerString {
                                string_idx: string_num,
                                freq_hz: hz,
                                velocity: vel_f32,
                                pluck_pos: 0.18,
                                palm_mute: 0.0,
                                harmonic_node: None,
                            });
                            self.active_synth_strings.insert((slot_idx, note), string_num);
                            let stack = self.string_held_notes.entry(string_num).or_default();
                            stack.retain(|(s, n, _, _)| !(*s == slot_idx && *n == note));
                            stack.push((slot_idx, note, hz, vel_f32));
                        }
                    }

                    if let Some(port_idx) = self.port_index {
                        if let Some(midi_note_frac) =
                            freq_table.string_fret_to_midi_note_number(part, string_num, fret)
                        {
                            let base_note = midi_note_frac.round() as u8;
                            let semitone_diff = (midi_note_frac - (base_note as f64)) as f32;
                            let pitch_bend_val = crate::midi::calculate_pitch_bend(
                                semitone_diff,
                                self.pb_range,
                            );
                            let key = midly::num::u7::from(base_note.min(127));
                            let vel = midly::num::u7::from(velocity.clamp(1, 127));

                            self.send_raw_note_on(
                                port_idx,
                                channel,
                                key,
                                vel,
                                Some(pitch_bend_val),
                                self.is_mpe,
                                self.num_strings,
                                self.pb_range,
                            );
                            self.active_notes.insert((slot_idx, note), (port_idx, channel, key));
                        }
                    }
                    return true;
                }
            }
        } else if is_note_off {
            let mut handled = false;
            if let Some(string_num) = self.active_synth_strings.remove(&(slot_idx, note)) {
                let mut should_mute = true;
                let mut fallback_note = None;

                if let Some(stack) = self.string_held_notes.get_mut(&string_num) {
                    let was_top = stack.last().map(|(s, n, _, _)| *s == slot_idx && *n == note).unwrap_or(false);
                    stack.retain(|(s, n, _, _)| !(*s == slot_idx && *n == note));

                    if stack.is_empty() {
                        should_mute = true;
                    } else if was_top {
                        // Sounding note released, but another note on this string is still held!
                        // Fallback to the previous held note (voice stealing release / pull-off)
                        should_mute = false;
                        let (_, _, prev_hz, prev_vel) = *stack.last().unwrap();
                        fallback_note = Some((prev_hz, prev_vel));
                    } else {
                        // An underlying note was released while a newer note is still held and sounding.
                        // Do NOT mute or retrigger the sounding note!
                        should_mute = false;
                    }
                }

                if let Some(tx) = &self.synth_sender {
                    if should_mute {
                        tx.send(crate::synth::SynthCommand::MuteString {
                            string_idx: string_num,
                            release_rate: 0.995,
                        });
                    } else if let Some((hz, vel)) = fallback_note {
                        tx.send(crate::synth::SynthCommand::TriggerString {
                            string_idx: string_num,
                            freq_hz: hz,
                            velocity: vel * 0.9,
                            pluck_pos: 0.18,
                            palm_mute: 0.0,
                            harmonic_node: None,
                        });
                    }
                    handled = true;
                }
            }
            if let Some((p_idx, ch, key)) = self.active_notes.remove(&(slot_idx, note)) {
                self.send_raw_note_off(p_idx, ch, key);
                handled = true;
            }
            return handled;
        }

        false
    }

    pub fn silence_all_held_notes(&mut self) {
        let had_synth_notes =
            !self.active_synth_strings.is_empty() || !self.string_held_notes.is_empty();
        if had_synth_notes {
            if let Some(tx) = &self.synth_sender {
                tx.all_notes_off();
            }
        }
        self.active_synth_strings.clear();
        self.string_held_notes.clear();
        let active = std::mem::take(&mut self.active_notes);
        for (_, (port_idx, ch, key)) in active {
            self.send_raw_note_off(port_idx, ch, key);
        }
    }

    pub fn silence_slot_notes(&mut self, slot_idx: usize) {
        if let Some(tx) = &self.synth_sender {
            for (string_num, stack) in &mut self.string_held_notes {
                let had_notes = !stack.is_empty();
                stack.retain(|(s, _, _, _)| *s != slot_idx);
                if had_notes && stack.is_empty() {
                    tx.send(crate::synth::SynthCommand::MuteString {
                        string_idx: *string_num,
                        release_rate: 0.995,
                    });
                } else if !stack.is_empty() {
                    let (_, _, prev_hz, prev_vel) = *stack.last().unwrap();
                    tx.send(crate::synth::SynthCommand::TriggerString {
                        string_idx: *string_num,
                        freq_hz: prev_hz,
                        velocity: prev_vel * 0.9,
                        pluck_pos: 0.18,
                        palm_mute: 0.0,
                        harmonic_node: None,
                    });
                }
            }
        }
        self.string_held_notes.retain(|_, stack| !stack.is_empty());
        self.active_synth_strings.retain(|(s, _), _| *s != slot_idx);
        let to_silence: Vec<((usize, u8), (usize, midly::num::u4, midly::num::u7))> = self
            .active_notes
            .iter()
            .filter(|((s, _), _)| *s == slot_idx)
            .map(|(k, v)| (*k, *v))
            .collect();
        for (k, (port_idx, ch, key)) in to_silence {
            self.active_notes.remove(&k);
            self.send_raw_note_off(port_idx, ch, key);
        }
    }

    fn send_raw_note_on(
        &self,
        port_index: usize,
        channel: midly::num::u4,
        key: midly::num::u7,
        velocity: midly::num::u7,
        pitch_bend: Option<u16>,
        is_mpe: bool,
        member_channels: u8,
        pb_range: u8,
    ) {
        if cfg!(test) {
            return;
        }
        let Some(connections) = &self.connections else {
            return;
        };
        let _ = crate::midi::ensure_cached_connection(connections, port_index);
        let Ok(mut guard) = connections.lock() else {
            return;
        };
        if let Some(cached) = guard.iter_mut().find(|c| c.port_index == port_index) {
            let conn_out = &mut cached.conn;
            if is_mpe {
                crate::midi::send_mpe_configuration(conn_out, member_channels.min(15));
            }
            let ch = channel.as_int();
            let _ = conn_out.send(&[0xB0 | ch, 101, 0]);
            let _ = conn_out.send(&[0xB0 | ch, 100, 0]);
            let _ = conn_out.send(&[0xB0 | ch, 6, pb_range.min(127)]);
            let _ = conn_out.send(&[0xB0 | ch, 38, 0]);

            if let Some(pb_val) = pitch_bend {
                let pb_msg = midly::MidiMessage::PitchBend {
                    bend: midly::PitchBend(midly::num::u14::from(pb_val)),
                };
                let bytes = crate::midi::serialize_midi_message(channel, &pb_msg);
                if !bytes.is_empty() {
                    let _ = conn_out.send(&bytes);
                }
            }

            let note_on = midly::MidiMessage::NoteOn { key, vel: velocity };
            let bytes = crate::midi::serialize_midi_message(channel, &note_on);
            if !bytes.is_empty() {
                let _ = conn_out.send(&bytes);
            }
        }
    }

    fn send_raw_note_off(
        &self,
        port_index: usize,
        channel: midly::num::u4,
        key: midly::num::u7,
    ) {
        if cfg!(test) {
            return;
        }
        let Some(connections) = &self.connections else {
            return;
        };
        let Ok(mut guard) = connections.lock() else {
            return;
        };
        if let Some(cached) = guard.iter_mut().find(|c| c.port_index == port_index) {
            let note_off = midly::MidiMessage::NoteOff {
                key,
                vel: midly::num::u7::from(64),
            };
            let bytes = crate::midi::serialize_midi_message(channel, &note_off);
            if !bytes.is_empty() {
                let _ = cached.conn.send(&bytes);
            }
        }
    }
}

/// Manages up to 4 live `midir::MidiInputConnection`s and tracks held pads + 500ms release latch.
pub struct GridInputManager {
    pub slots: [GridControllerSlotConfig; MAX_GRID_CONTROLLERS],
    pub selected_port_ids: [Option<usize>; MAX_GRID_CONTROLLERS],
    pub available_ports: Vec<MidiPortInfo>,
    connections: [Option<midir::MidiInputConnection<()>>; MAX_GRID_CONTROLLERS],
    tx: Sender<GridMidiEvent>,
    rx: Receiver<GridMidiEvent>,
    /// Currently held raw pads: `(slot_idx, midi_note) -> (string, fret)`
    pub held_pads: BTreeMap<(usize, u8), (u8, i32)>,
    /// Accumulated chord notes currently buffered on the active event: `string (1..=N) -> fret`.
    pub buffered_chord: BTreeMap<u8, i32>,
    /// Whether the editor is currently in Grid Controller Input Mode (light-red cursor).
    pub is_grid_input_mode: bool,
    /// Whether "Just Play" mode is active (forwards MIDI through fretboard lookup to MIDI out without tab interception).
    pub just_play_mode: bool,
    /// Timestamp when the last held pad was released (`held_pads` transitioned from non-empty to empty).
    pub release_latch_start: Option<Instant>,
    /// Active 4-corner calibration wizard state: `(slot_idx, step, partial_calibration)`
    pub active_calibration: Option<(usize, CalibrationStep, GridCalibration)>,
    /// Shared live play state for background MIDI dispatch
    pub live_play_state: Arc<Mutex<GridLivePlayState>>,
}

impl Default for GridInputManager {
    fn default() -> Self {
        Self::new()
    }
}

impl GridInputManager {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let available_ports = if cfg!(test) {
            Vec::new()
        } else {
            get_midi_input_ports()
        };
        Self {
            slots: Default::default(),
            selected_port_ids: [None; MAX_GRID_CONTROLLERS],
            available_ports,
            connections: [None, None, None, None],
            tx,
            rx,
            held_pads: BTreeMap::new(),
            buffered_chord: BTreeMap::new(),
            is_grid_input_mode: false,
            just_play_mode: false,
            release_latch_start: None,
            active_calibration: None,
            live_play_state: Arc::new(Mutex::new(GridLivePlayState::default())),
        }
    }

    /// Sets or clears "Just Play" mode. If turning off, returns any NoteOff events needed for currently held pads.
    pub fn set_just_play_mode(&mut self, active: bool) -> Vec<GridLivePlayEvent> {
        if active && !self.has_connected_and_calibrated_controller() {
            return Vec::new();
        }
        let mut note_offs = Vec::new();
        if self.just_play_mode && !active {
            for ((_, _), &(string, fret)) in &self.held_pads {
                note_offs.push(GridLivePlayEvent {
                    string,
                    fret,
                    is_note_on: false,
                    velocity: 0,
                });
            }
            self.held_pads.clear();
            if let Ok(mut state) = self.live_play_state.lock() {
                state.silence_all_held_notes();
            }
        }
        self.just_play_mode = active;
        if let Ok(mut state) = self.live_play_state.lock() {
            state.just_play_mode = active;
            if active {
                state.slots = self.slots.clone();
            }
        }
        note_offs
    }

    /// Updates a controller slot's `fret_offset` (`0..=48`) and immediately pushes it into the
    /// thread-safe `live_play_state` so "Just Play" MIDI callbacks apply the new offset on the
    /// very next pad press without requiring "Just Play" to be toggled off.
    pub fn set_fret_offset(&mut self, slot_idx: usize, fret_offset: i32) {
        if slot_idx < MAX_GRID_CONTROLLERS {
            let clamped = fret_offset.clamp(0, 48);
            self.slots[slot_idx].fret_offset = clamped;
            if let Ok(mut state) = self.live_play_state.lock() {
                state.slots[slot_idx].fret_offset = clamped;
            }
        }
    }

    pub fn refresh_ports(&mut self) {
        self.available_ports = get_midi_input_ports();
        for slot_idx in 0..MAX_GRID_CONTROLLERS {
            if let Some(id) = self.selected_port_ids[slot_idx] {
                if !self.available_ports.iter().any(|p| p.id == id) {
                    self.disconnect_slot(slot_idx);
                }
            }
        }
    }

    pub fn connect_slot(
        &mut self,
        slot_idx: usize,
        port_id: Option<usize>,
        ctx: Option<eframe::egui::Context>,
    ) -> Result<(), String> {
        if slot_idx >= MAX_GRID_CONTROLLERS {
            return Err("Invalid controller slot".to_string());
        }
        self.disconnect_slot(slot_idx);
        let Some(pid) = port_id else {
            return Ok(());
        };

        let midi_in = midir::MidiInput::new(&format!("guitab_grid_in_{}", slot_idx))
            .map_err(|e| format!("Failed to initialize MIDI input: {}", e))?;
        let ports = midi_in.ports();
        let port = ports
            .get(pid)
            .ok_or_else(|| format!("MIDI input port {} not found", pid))?;
        let port_name = midi_in
            .port_name(port)
            .unwrap_or_else(|_| format!("Input Port {}", pid));

        let tx = self.tx.clone();
        let live_state = Arc::clone(&self.live_play_state);
        let conn = midi_in
            .connect(
                port,
                &format!("guitab_grid_conn_{}", slot_idx),
                move |_stamp, message, _| {
                    if message.len() >= 3 {
                        let status = message[0] & 0xF0;
                        let note = message[1];
                        let velocity = message[2];

                        let handled = if let Ok(mut state) = live_state.lock() {
                            if state.just_play_mode {
                                state.handle_midi_event(slot_idx, status, note, velocity)
                            } else {
                                false
                            }
                        } else {
                            false
                        };

                        if !handled {
                            let mut sent = false;
                            if status == 0x90 && velocity > 0 {
                                let _ = tx.send(GridMidiEvent {
                                    slot_idx,
                                    note,
                                    is_note_on: true,
                                    velocity,
                                });
                                sent = true;
                            } else if status == 0x80 || (status == 0x90 && velocity == 0) {
                                let _ = tx.send(GridMidiEvent {
                                    slot_idx,
                                    note,
                                    is_note_on: false,
                                    velocity: 0,
                                });
                                sent = true;
                            }
                            if sent {
                                if let Some(c) = &ctx {
                                    c.request_repaint();
                                }
                            }
                        }
                    }
                },
                (),
            )
            .map_err(|e| format!("Failed to connect MIDI input port: {}", e))?;

        self.connections[slot_idx] = Some(conn);
        self.selected_port_ids[slot_idx] = Some(pid);
        self.slots[slot_idx].enabled = true;
        self.slots[slot_idx].port_name = Some(port_name.clone());

        // Check if there is a saved calibration for this device name
        let saved = load_saved_grid_calibrations();
        if let Some(cal) = find_saved_calibration(&port_name, &saved) {
            self.slots[slot_idx].calibration = cal;
            self.slots[slot_idx].is_calibrated = true;
        } else {
            self.slots[slot_idx].is_calibrated = false;
        }
        if let Ok(mut state) = self.live_play_state.lock() {
            state.slots[slot_idx] = self.slots[slot_idx].clone();
        }
        Ok(())
    }

    pub fn disconnect_slot(&mut self, slot_idx: usize) {
        if slot_idx < MAX_GRID_CONTROLLERS {
            self.connections[slot_idx] = None;
            self.selected_port_ids[slot_idx] = None;
            self.slots[slot_idx].enabled = false;
            self.slots[slot_idx].port_name = None;
            self.slots[slot_idx].is_calibrated = false;
            self.held_pads.retain(|&(s, _), _| s != slot_idx);
            if let Ok(mut state) = self.live_play_state.lock() {
                state.silence_slot_notes(slot_idx);
                state.slots[slot_idx] = self.slots[slot_idx].clone();
            }
            if !self.has_connected_and_calibrated_controller() {
                self.just_play_mode = false;
                if let Ok(mut state) = self.live_play_state.lock() {
                    state.just_play_mode = false;
                }
            }
        }
    }

    /// Returns true if at least one connected controller has a completed, valid calibration.
    pub fn has_connected_and_calibrated_controller(&self) -> bool {
        for slot_idx in 0..MAX_GRID_CONTROLLERS {
            let slot = &self.slots[slot_idx];
            let is_connected = slot.enabled && (self.selected_port_ids[slot_idx].is_some() || slot.port_name.is_some() || cfg!(test));
            if is_connected && slot.is_calibrated && slot.calibration.solve_axes().is_some() {
                return true;
            }
        }
        false
    }

    pub fn active_controller_count(&self) -> usize {
        self.selected_port_ids.iter().filter(|p| p.is_some()).count()
    }

    pub fn start_calibration(&mut self, slot_idx: usize) {
        if slot_idx < MAX_GRID_CONTROLLERS {
            let current = self.slots[slot_idx].calibration;
            self.active_calibration = Some((slot_idx, CalibrationStep::UpperLeft, current));
        }
    }

    pub fn cancel_calibration(&mut self) {
        self.active_calibration = None;
    }

    pub fn exit_grid_input_mode(&mut self) {
        self.is_grid_input_mode = false;
        self.held_pads.clear();
        self.buffered_chord.clear();
        self.release_latch_start = None;
    }

    /// Injects a synthetic or hardware `GridMidiEvent` and returns:
    /// - `chord_changed`: `Some(BTreeMap<u8, i32>)` if the held chord changed and should be rendered on the current duration.
    /// - `calibration_completed`: `Some(usize)` if a 4-corner calibration just finished on that slot.
    /// - `live_play_event`: `Some(GridLivePlayEvent)` if "Just Play" mode is active and forwarded this note to MIDI out.
    pub fn process_event(
        &mut self,
        ev: GridMidiEvent,
        num_strings: u8,
        now: Instant,
    ) -> (Option<BTreeMap<u8, i32>>, Option<usize>, Option<GridLivePlayEvent>) {
        // 1. If calibrating this slot, consume NoteOn events for the 4 corners
        if let Some((cal_slot, step, mut cal)) = self.active_calibration {
            if cal_slot == ev.slot_idx && ev.is_note_on {
                match step {
                    CalibrationStep::UpperLeft => {
                        cal.upper_left = ev.note;
                        self.active_calibration =
                            Some((cal_slot, CalibrationStep::LowerLeft, cal));
                        return (None, None, None);
                    }
                    CalibrationStep::LowerLeft => {
                        cal.lower_left = ev.note;
                        self.active_calibration =
                            Some((cal_slot, CalibrationStep::UpperRight, cal));
                        return (None, None, None);
                    }
                    CalibrationStep::UpperRight => {
                        cal.upper_right = ev.note;
                        self.active_calibration =
                            Some((cal_slot, CalibrationStep::LowerRight, cal));
                        return (None, None, None);
                    }
                    CalibrationStep::LowerRight => {
                        cal.lower_right = ev.note;
                        if let Some((r_stride, c_stride, n_rows, n_cols)) =
                            cal.infer_physical_axes()
                        {
                            cal.row_stride = Some(r_stride);
                            cal.col_stride = Some(c_stride);
                            cal.num_rows = Some(n_rows);
                            cal.num_cols = Some(n_cols);
                        }
                        self.slots[cal_slot].calibration = cal;
                        self.slots[cal_slot].is_calibrated = true;
                        self.active_calibration = None;
                        if let Ok(mut state) = self.live_play_state.lock() {
                            state.slots[cal_slot] = self.slots[cal_slot].clone();
                        }
                        return (None, Some(cal_slot), None);
                    }
                }
            }
            return (None, None, None);
        }

        // 2. Normal note input processing
        let Some(slot) = self.slots.get(ev.slot_idx) else {
            return (None, None, None);
        };

        // 3. "Just Play" mode: forward string/fret note directly to live MIDI output without tab interception
        if self.just_play_mode {
            if ev.is_note_on {
                if let Some((string_num, col)) = slot.calibration.map_note(ev.note, num_strings) {
                    let fret = (col + slot.fret_offset).max(0);
                    self.held_pads
                        .insert((ev.slot_idx, ev.note), (string_num, fret));
                    let live_ev = GridLivePlayEvent {
                        string: string_num,
                        fret,
                        is_note_on: true,
                        velocity: ev.velocity,
                    };
                    return (None, None, Some(live_ev));
                }
            } else if let Some((string_num, fret)) = self.held_pads.remove(&(ev.slot_idx, ev.note)) {
                let live_ev = GridLivePlayEvent {
                    string: string_num,
                    fret,
                    is_note_on: false,
                    velocity: 0,
                };
                return (None, None, Some(live_ev));
            }
            return (None, None, None);
        }

        if ev.is_note_on {
            if let Some((string_num, col)) = slot.calibration.map_note(ev.note, num_strings) {
                let fret = (col + slot.fret_offset).max(0);
                self.is_grid_input_mode = true;
                self.release_latch_start = None; // Cancel pending 500ms finalize timer while any pad is held

                // New keypresses following a state where there are note-offs of all pressed keys
                // results in overwriting the full current set of red notes in the input buffer.
                if self.held_pads.is_empty() {
                    self.buffered_chord.clear();
                }

                // Pressing new fret/columns keys on that same string/row replaces current note on that string/row
                self.buffered_chord.insert(string_num, fret);
                self.held_pads
                    .insert((ev.slot_idx, ev.note), (string_num, fret));

                return (Some(self.buffered_chord.clone()), None, None);
            }
        } else if self.held_pads.remove(&(ev.slot_idx, ev.note)).is_some() {
            // Note-off: do NOT remove released notes from buffered_chord; hold all prior pressed keys in the tab input buffer
            if self.held_pads.is_empty() {
                // All pads released! Start the 500ms release latch without wiping the chord on the score
                if self.is_grid_input_mode && !self.buffered_chord.is_empty() {
                    self.release_latch_start = Some(now);
                }
            }
            return (None, None, None);
        }

        (None, None, None)
    }

    /// Returns the currently buffered chord mapped by `string (1..=N) -> fret`.
    pub fn current_chord(&self) -> BTreeMap<u8, i32> {
        self.buffered_chord.clone()
    }

    /// Polls all queued MIDI events and checks whether the 500ms release latch has expired.
    /// Returns `(latest_chord_update, should_finalize_and_advance, finished_calibration_slot, live_play_events)`.
    pub fn poll(
        &mut self,
        num_strings: u8,
        now: Instant,
    ) -> (Option<BTreeMap<u8, i32>>, bool, Option<usize>, Vec<GridLivePlayEvent>) {
        let mut latest_chord = None;
        let mut cal_done = None;
        let mut live_events = Vec::new();

        while let Ok(ev) = self.rx.try_recv() {
            let (chord_upd, cal_slot, live_ev) = self.process_event(ev, num_strings, now);
            if chord_upd.is_some() {
                latest_chord = chord_upd;
            }
            if let Some(s) = cal_slot {
                cal_done = Some(s);
                self.slots[s].is_calibrated = true;
                if let Some(name) = &self.slots[s].port_name {
                    let _ = save_grid_calibration_for_device(name, &self.slots[s].calibration);
                }
            }
            if let Some(le) = live_ev {
                live_events.push(le);
            }
        }

        let mut should_finalize = false;
        if self.is_grid_input_mode && self.held_pads.is_empty() {
            if let Some(latch_start) = self.release_latch_start {
                if now.saturating_duration_since(latch_start)
                    >= Duration::from_millis(GRID_RELEASE_LATCH_MS)
                {
                    self.release_latch_start = None;
                    self.buffered_chord.clear();
                    should_finalize = true;
                }
            }
        }

        (latest_chord, should_finalize, cal_done, live_events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_4_corner_calibration_standard_launchpad_layout() {
        // 6 strings, 8 columns:
        // Upper-left = 76 (String 1, Fret 0)
        // Lower-left = 36 (String 6, Fret 0 -> row_stride = -8)
        // Upper-right = 83 (String 1, Fret 7 -> col_stride = +1)
        // Lower-right = 43 (String 6, Fret 7)
        let cal = GridCalibration::new_corners(76, 36, 83, 43);
        assert_eq!(cal.map_note(76, 6), Some((1, 0)));
        assert_eq!(cal.map_note(83, 6), Some((1, 7)));
        assert_eq!(cal.map_note(36, 6), Some((6, 0)));
        assert_eq!(cal.map_note(43, 6), Some((6, 7)));
        // Middle pad: String 3 (row 2 -> 76 - 16 = 60), Fret 4 (+4 = 64)
        assert_eq!(cal.map_note(64, 6), Some((3, 4)));
        // Out of bounds note
        assert_eq!(cal.map_note(12, 6), None);
    }

    #[test]
    fn test_8_row_9_col_grid_controller_truncation_for_fewer_strings() {
        // An 8-row x 9-column grid controller:
        // Row stride = +9, Col stride = +1 (9 columns 0..8)
        // Row 0: 0..8   (String 1)
        // Row 1: 9..17  (String 2)
        // Row 2: 18..26 (String 3)
        // Row 3: 27..35 (String 4)
        // Row 4: 36..44 (String 5)
        // Row 5: 45..53 (String 6)
        // Row 6: 54..62 (String 7)
        // Row 7: 63..71 (String 8)
        // Upper-left = 0, Lower-left = 63, Upper-right = 8, Lower-right = 71
        let cal = GridCalibration::new_corners(0, 63, 8, 71);
        assert_eq!(cal.solve_axes(), Some((9, 1, 8, 9)));

        // 1. For an 8-string instrument:
        // Top-left maps to String 1 Fret 0
        assert_eq!(cal.map_note(0, 8), Some((1, 0)));
        // Top-right maps to String 1 Fret 8
        assert_eq!(cal.map_note(8, 8), Some((1, 8)));
        // Row 1 maps to String 2
        assert_eq!(cal.map_note(9, 8), Some((2, 0)));
        // Row 5 maps to String 6
        assert_eq!(cal.map_note(45, 8), Some((6, 0)));
        // Row 6 maps to String 7
        assert_eq!(cal.map_note(54, 8), Some((7, 0)));
        // Row 7 (bottom row) maps to String 8
        assert_eq!(cal.map_note(63, 8), Some((8, 0)));
        assert_eq!(cal.map_note(71, 8), Some((8, 8)));

        // 2. For a 7-string instrument:
        // Strings 1-6 mapping is completely UNTOUCHED
        assert_eq!(cal.map_note(0, 7), Some((1, 0)));
        assert_eq!(cal.map_note(9, 7), Some((2, 0)));
        assert_eq!(cal.map_note(45, 7), Some((6, 0)));
        // String 7 is mapped
        assert_eq!(cal.map_note(54, 7), Some((7, 0)));
        // Bottom row (Row 7 / String 8 pads) is truncated and unmapped!
        assert_eq!(cal.map_note(63, 7), None);
        assert_eq!(cal.map_note(71, 7), None);

        // 3. For a 6-string instrument:
        // Strings 1-6 mapping is STILL 100% UNTOUCHED
        assert_eq!(cal.map_note(0, 6), Some((1, 0)));
        assert_eq!(cal.map_note(8, 6), Some((1, 8)));
        assert_eq!(cal.map_note(9, 6), Some((2, 0)));
        assert_eq!(cal.map_note(45, 6), Some((6, 0)));
        assert_eq!(cal.map_note(53, 6), Some((6, 8)));
        // Bottom rows (Row 6 and Row 7) are truncated and unmapped!
        assert_eq!(cal.map_note(54, 6), None);
        assert_eq!(cal.map_note(62, 6), None);
        assert_eq!(cal.map_note(63, 6), None);
        assert_eq!(cal.map_note(71, 6), None);

        // 4. For a 4-string bass:
        // Strings 1-4 are mapped
        assert_eq!(cal.map_note(0, 4), Some((1, 0)));
        assert_eq!(cal.map_note(27, 4), Some((4, 0)));
        // Rows 4-7 are truncated and unmapped
        assert_eq!(cal.map_note(36, 4), None);
        assert_eq!(cal.map_note(45, 4), None);
        assert_eq!(cal.map_note(54, 4), None);
        assert_eq!(cal.map_note(63, 4), None);
    }

    #[test]
    fn test_launchpad_pro_8_row_9_col_programmer_layout_truncation() {
        // Launchpad Pro programmer layout: row stride = -10, col stride = +1 (9 columns 81..89)
        // Row 0: 81..89 (String 1)
        // Row 1: 71..79 (String 2)
        // Row 5: 31..39 (String 6)
        // Row 6: 21..29 (String 7)
        // Row 7: 11..19 (String 8)
        let cal = GridCalibration::new_corners(81, 11, 89, 19);
        assert_eq!(cal.solve_axes(), Some((-10, 1, 8, 9)));

        // 8 strings:
        assert_eq!(cal.map_note(81, 8), Some((1, 0)));
        assert_eq!(cal.map_note(31, 8), Some((6, 0)));
        assert_eq!(cal.map_note(21, 8), Some((7, 0)));
        assert_eq!(cal.map_note(11, 8), Some((8, 0)));

        // 6 strings: Strings 1-6 unchanged, rows 6 & 7 truncated
        assert_eq!(cal.map_note(81, 6), Some((1, 0)));
        assert_eq!(cal.map_note(31, 6), Some((6, 0)));
        assert_eq!(cal.map_note(21, 6), None);
        assert_eq!(cal.map_note(11, 6), None);
    }

    #[test]
    fn test_grid_input_mode_live_chord_and_500ms_latch() {
        let mut mgr = GridInputManager::new();
        mgr.slots[0].enabled = true;
        mgr.slots[0].fret_offset = 5; // Leftmost column is fret 5

        let t0 = Instant::now();

        // 1. Press pad (String 1, Col 0 -> Fret 5)
        let (chord, ..) = mgr.process_event(
            GridMidiEvent {
                slot_idx: 0,
                note: 76,
                is_note_on: true,
                velocity: 100,
            },
            6,
            t0,
        );
        assert!(mgr.is_grid_input_mode);
        let chord = chord.expect("Should emit live chord update");
        assert_eq!(chord.get(&1), Some(&5));

        // 2. Add second finger to chord (String 2, Col 2 -> note 76 - 8 + 2 = 70 -> Fret 7)
        let (chord2, ..) = mgr.process_event(
            GridMidiEvent {
                slot_idx: 0,
                note: 70,
                is_note_on: true,
                velocity: 100,
            },
            6,
            t0 + Duration::from_millis(50),
        );
        let chord2 = chord2.expect("Should emit updated 2-note chord");
        assert_eq!(chord2.get(&1), Some(&5));
        assert_eq!(chord2.get(&2), Some(&7));

        // 3. Release first finger while still holding second finger -> retains both notes in tab input buffer!
        let (chord3, ..) = mgr.process_event(
            GridMidiEvent {
                slot_idx: 0,
                note: 76,
                is_note_on: false,
                velocity: 0,
            },
            6,
            t0 + Duration::from_millis(120),
        );
        assert!(chord3.is_none(), "NoteOff should not delete prior held notes from tab input buffer");
        assert_eq!(mgr.buffered_chord.len(), 2);
        assert_eq!(mgr.buffered_chord.get(&1), Some(&5));
        assert_eq!(mgr.buffered_chord.get(&2), Some(&7));
        assert!(mgr.release_latch_start.is_none(), "Release latch should not start while second finger is held");

        // 4. Release last finger -> starts 500ms timer, does NOT wipe chord from input buffer
        let (chord4, ..) = mgr.process_event(
            GridMidiEvent {
                slot_idx: 0,
                note: 70,
                is_note_on: false,
                velocity: 0,
            },
            6,
            t0 + Duration::from_millis(200),
        );
        assert!(chord4.is_none());
        assert_eq!(mgr.buffered_chord.len(), 2);
        assert!(mgr.release_latch_start.is_some());

        // 5. Poll at +400ms (only 200ms after release) -> should NOT finalize yet
        let (_, should_finalize_early, ..) = mgr.poll(6, t0 + Duration::from_millis(400));
        assert!(!should_finalize_early);
        assert_eq!(mgr.buffered_chord.len(), 2);

        // 6. Poll at +705ms (505ms after release) -> SHOULD finalize and advance!
        let (_, should_finalize_now, ..) = mgr.poll(6, t0 + Duration::from_millis(705));
        assert!(should_finalize_now);
        assert!(mgr.release_latch_start.is_none());
        assert!(mgr.buffered_chord.is_empty());
        assert!(mgr.is_grid_input_mode); // Remains in Grid Input Mode until Esc
    }

    #[test]
    fn test_grid_input_replace_note_on_same_string() {
        let mut mgr = GridInputManager::new();
        mgr.slots[0].enabled = true;
        mgr.slots[0].fret_offset = 0;

        let t0 = Instant::now();

        // 1. Press String 1 Col 3 -> Fret 3
        let (c1, ..) = mgr.process_event(
            GridMidiEvent {
                slot_idx: 0,
                note: 76 + 3, // String 1 Col 3
                is_note_on: true,
                velocity: 100,
            },
            6,
            t0,
        );
        assert_eq!(c1.unwrap().get(&1), Some(&3));

        // 2. Press String 1 Col 7 (Fret 7) while still holding Col 3 -> replaces String 1 note with 7
        let (c2, ..) = mgr.process_event(
            GridMidiEvent {
                slot_idx: 0,
                note: 76 + 7,
                is_note_on: true,
                velocity: 100,
            },
            6,
            t0 + Duration::from_millis(50),
        );
        let chord2 = c2.unwrap();
        assert_eq!(chord2.len(), 1);
        assert_eq!(chord2.get(&1), Some(&7));

        // 3. Press String 1 Col 5 (Fret 5) -> replaces String 1 note with 5
        let (c3, ..) = mgr.process_event(
            GridMidiEvent {
                slot_idx: 0,
                note: 76 + 5,
                is_note_on: true,
                velocity: 100,
            },
            6,
            t0 + Duration::from_millis(100),
        );
        let chord3 = c3.unwrap();
        assert_eq!(chord3.len(), 1);
        assert_eq!(chord3.get(&1), Some(&5));

        // 4. Release all pads -> buffer retains Fret 5
        mgr.process_event(
            GridMidiEvent { slot_idx: 0, note: 76 + 3, is_note_on: false, velocity: 0 },
            6,
            t0 + Duration::from_millis(150),
        );
        mgr.process_event(
            GridMidiEvent { slot_idx: 0, note: 76 + 7, is_note_on: false, velocity: 0 },
            6,
            t0 + Duration::from_millis(160),
        );
        mgr.process_event(
            GridMidiEvent { slot_idx: 0, note: 76 + 5, is_note_on: false, velocity: 0 },
            6,
            t0 + Duration::from_millis(170),
        );
        assert_eq!(mgr.buffered_chord.get(&1), Some(&5));
        assert!(mgr.release_latch_start.is_some());
    }

    #[test]
    fn test_grid_input_overwrite_after_all_notes_released() {
        let mut mgr = GridInputManager::new();
        mgr.slots[0].enabled = true;
        mgr.slots[0].fret_offset = 0;

        let t0 = Instant::now();

        // 1. Play chord: String 1 Fret 3 and String 2 Fret 5
        mgr.process_event(
            GridMidiEvent { slot_idx: 0, note: 76 + 3, is_note_on: true, velocity: 100 },
            6,
            t0,
        );
        let (c1, ..) = mgr.process_event(
            GridMidiEvent { slot_idx: 0, note: 68 + 5, is_note_on: true, velocity: 100 },
            6,
            t0 + Duration::from_millis(20),
        );
        let chord1 = c1.unwrap();
        assert_eq!(chord1.get(&1), Some(&3));
        assert_eq!(chord1.get(&2), Some(&5));

        // 2. Release both keys -> note-offs of all pressed keys
        mgr.process_event(
            GridMidiEvent { slot_idx: 0, note: 76 + 3, is_note_on: false, velocity: 0 },
            6,
            t0 + Duration::from_millis(50),
        );
        mgr.process_event(
            GridMidiEvent { slot_idx: 0, note: 68 + 5, is_note_on: false, velocity: 0 },
            6,
            t0 + Duration::from_millis(60),
        );
        assert!(mgr.held_pads.is_empty());
        assert!(mgr.release_latch_start.is_some());
        assert_eq!(mgr.buffered_chord.len(), 2);

        // 3. Before 500ms passes (e.g. +150ms), press a new key: String 3 Fret 4
        // Following note-offs of all pressed keys, this MUST overwrite the full set of red notes!
        let (c2, ..) = mgr.process_event(
            GridMidiEvent { slot_idx: 0, note: 60 + 4, is_note_on: true, velocity: 100 },
            6,
            t0 + Duration::from_millis(150),
        );
        let chord2 = c2.expect("Should emit new chord");
        assert_eq!(chord2.len(), 1, "Prior chord notes must be fully overwritten!");
        assert_eq!(chord2.get(&3), Some(&4));
        assert_eq!(chord2.get(&1), None);
        assert_eq!(chord2.get(&2), None);
        assert!(mgr.release_latch_start.is_none(), "Timer must reset on new keypress");

        // 4. Add String 4 Fret 2 while holding String 3 Fret 4
        let (c3, ..) = mgr.process_event(
            GridMidiEvent { slot_idx: 0, note: 52 + 2, is_note_on: true, velocity: 100 },
            6,
            t0 + Duration::from_millis(180),
        );
        let chord3 = c3.unwrap();
        assert_eq!(chord3.len(), 2);
        assert_eq!(chord3.get(&3), Some(&4));
        assert_eq!(chord3.get(&4), Some(&2));

        // 5. Release both and finalize after 500ms
        mgr.process_event(
            GridMidiEvent { slot_idx: 0, note: 60 + 4, is_note_on: false, velocity: 0 },
            6,
            t0 + Duration::from_millis(220),
        );
        mgr.process_event(
            GridMidiEvent { slot_idx: 0, note: 52 + 2, is_note_on: false, velocity: 0 },
            6,
            t0 + Duration::from_millis(230),
        );
        let (_, should_finalize, ..) = mgr.poll(6, t0 + Duration::from_millis(740));
        assert!(should_finalize);
        assert!(mgr.buffered_chord.is_empty());
    }

    #[test]
    fn test_just_play_mode_forwards_live_events_without_grid_input_mode() {
        let mut mgr = GridInputManager::new();
        mgr.slots[0].enabled = true;
        mgr.slots[0].is_calibrated = true;
        mgr.slots[0].fret_offset = 2; // Leftmost column is fret 2
        mgr.just_play_mode = true;

        let t0 = Instant::now();

        // 1. Press pad (String 1, Col 0 -> Fret 2)
        let (chord, cal, live_ev) = mgr.process_event(
            GridMidiEvent {
                slot_idx: 0,
                note: 76,
                is_note_on: true,
                velocity: 95,
            },
            6,
            t0,
        );
        assert!(!mgr.is_grid_input_mode, "Must NOT enter red grid input mode");
        assert!(chord.is_none(), "Must NOT update tab chord buffer");
        assert!(cal.is_none());
        assert_eq!(
            live_ev,
            Some(GridLivePlayEvent {
                string: 1,
                fret: 2,
                is_note_on: true,
                velocity: 95,
            })
        );
        assert!(mgr.buffered_chord.is_empty(), "Tab buffered chord must remain empty");
        assert_eq!(mgr.held_pads.len(), 1);

        // 2. Release pad -> emits NoteOff live event, tab remains completely untouched
        let (chord2, _, live_ev2) = mgr.process_event(
            GridMidiEvent {
                slot_idx: 0,
                note: 76,
                is_note_on: false,
                velocity: 0,
            },
            6,
            t0 + Duration::from_millis(100),
        );
        assert!(!mgr.is_grid_input_mode);
        assert!(chord2.is_none());
        assert_eq!(
            live_ev2,
            Some(GridLivePlayEvent {
                string: 1,
                fret: 2,
                is_note_on: false,
                velocity: 0,
            })
        );
        assert!(mgr.release_latch_start.is_none(), "Must NOT start 500ms tab advance latch");
        assert!(mgr.held_pads.is_empty());

        // 3. Toggling off Just Play mode with held notes clears them and emits note-offs
        mgr.process_event(
            GridMidiEvent {
                slot_idx: 0,
                note: 76 + 4,
                is_note_on: true,
                velocity: 80,
            },
            6,
            t0 + Duration::from_millis(200),
        );
        assert_eq!(mgr.held_pads.len(), 1);
        let note_offs = mgr.set_just_play_mode(false);
        assert_eq!(note_offs.len(), 1);
        assert_eq!(note_offs[0].string, 1);
        assert_eq!(note_offs[0].fret, 6);
        assert!(!note_offs[0].is_note_on);
        assert!(mgr.held_pads.is_empty());
        assert!(!mgr.just_play_mode);
    }

    #[test]
    fn test_just_play_disabled_when_uncalibrated() {
        let mut mgr = GridInputManager::new();
        // Disconnected / uncalibrated initially
        assert!(!mgr.has_connected_and_calibrated_controller());
        assert!(mgr.set_just_play_mode(true).is_empty());
        assert!(!mgr.just_play_mode);

        // Connected but not calibrated
        mgr.slots[0].enabled = true;
        mgr.slots[0].is_calibrated = false;
        assert!(!mgr.has_connected_and_calibrated_controller());
        assert!(mgr.set_just_play_mode(true).is_empty());
        assert!(!mgr.just_play_mode);

        // Connected and calibrated
        mgr.slots[0].is_calibrated = true;
        assert!(mgr.has_connected_and_calibrated_controller());
        mgr.set_just_play_mode(true);
        assert!(mgr.just_play_mode);
    }

    #[test]
    fn test_grid_calibration_yaml_roundtrip_and_matching() {
        let mut map = BTreeMap::new();
        let cal = GridCalibration::new_corners(81, 11, 88, 18);
        map.insert("Launchpad Pro MK3 LPProMK3 MIDI".to_string(), cal);

        let yaml = serialize_grid_calibrations_to_yaml(&map).expect("Serialize failed");
        let loaded = parse_grid_calibrations_from_yaml(&yaml).expect("Parse failed");
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded.get("Launchpad Pro MK3 LPProMK3 MIDI"), Some(&cal));

        // Exact match
        let found = find_saved_calibration("Launchpad Pro MK3 LPProMK3 MIDI", &loaded);
        assert_eq!(found, Some(cal));

        // Case-insensitive / substring match (e.g. system adds port number or prefix)
        let found_sub = find_saved_calibration("Launchpad Pro MK3 LPProMK3 MIDI 1", &loaded);
        assert_eq!(found_sub, Some(cal));

        let found_short = find_saved_calibration("Launchpad Pro MK3", &loaded);
        assert_eq!(found_short, Some(cal));

        let not_found = find_saved_calibration("LinnStrument", &loaded);
        assert!(not_found.is_none());
    }

    #[test]
    fn test_live_play_state_background_dispatch_and_silencing() {
        let mut state = GridLivePlayState::default();
        state.just_play_mode = true;
        state.port_index = Some(0);
        state.num_strings = 6;
        state.slots[0].enabled = true;
        state.slots[0].is_calibrated = true;
        state.slots[0].calibration = GridCalibration::new_corners(76, 36, 83, 43);

        // 1. Uncalibrated / disabled slot returns false
        assert!(!state.handle_midi_event(1, 0x90, 60, 100));

        // 2. Percussion mode test
        state.is_percussion = true;
        state.percussion_channel = 10;
        let mut lines = HashMap::new();
        // Line 1: Primary 42 (Closed HH), Letter overrides: [46 (Open HH), 44 (Pedal HH)]
        lines.insert(1, (42, vec![46, 44]));
        state.percussion_lines = lines;

        // Note-on pad at String 1, Col 0 (Pad 76) -> Fret 0 -> Primary sound 42
        assert!(state.handle_midi_event(0, 0x90, 76, 100));
        assert!(state.active_notes.contains_key(&(0, 76)));
        let (_, ch, key) = state.active_notes.get(&(0, 76)).copied().unwrap();
        assert_eq!(ch.as_int(), 9); // Channel 10 is 0-indexed 9
        assert_eq!(key.as_int(), 42);

        // Note-on pad at String 1, Col 1 (Pad 77) -> Fret 1 -> Symbol override sound 46
        assert!(state.handle_midi_event(0, 0x90, 77, 90));
        assert!(state.active_notes.contains_key(&(0, 77)));
        let (_, _, key_sym) = state.active_notes.get(&(0, 77)).copied().unwrap();
        assert_eq!(key_sym.as_int(), 46);

        // Unmapped pad at String 1, Col 5 (Pad 81) -> Fret 5 (beyond 2 symbol overrides) must remain blank/silent!
        assert!(state.handle_midi_event(0, 0x90, 81, 100));
        assert!(
            !state.active_notes.contains_key(&(0, 81)),
            "Unmapped grid pad must NOT trigger a fallback snare Note-On"
        );

        // Release pad 76
        assert!(state.handle_midi_event(0, 0x80, 76, 0));
        assert!(!state.active_notes.contains_key(&(0, 76)));
        assert!(state.active_notes.contains_key(&(0, 77)));

        // Silencing clears any remaining active notes
        state.silence_all_held_notes();
        assert!(state.active_notes.is_empty());
    }

    #[test]
    fn test_grid_controller_voice_stealing_per_string() {
        use crate::synth::{SynthCommand, SynthEngine};
        let (engine, mut mixer) = SynthEngine::new_headless(48_000.0, 2);

        let tunings = vec![
            crate::mnx::StringTuning { string: 1, pitch: crate::mnx::Pitch { step: "E".to_string(), alter: None, octave: 4, ext: Default::default() } },
            crate::mnx::StringTuning { string: 2, pitch: crate::mnx::Pitch { step: "B".to_string(), alter: None, octave: 3, ext: Default::default() } },
            crate::mnx::StringTuning { string: 3, pitch: crate::mnx::Pitch { step: "G".to_string(), alter: None, octave: 3, ext: Default::default() } },
            crate::mnx::StringTuning { string: 4, pitch: crate::mnx::Pitch { step: "D".to_string(), alter: None, octave: 3, ext: Default::default() } },
            crate::mnx::StringTuning { string: 5, pitch: crate::mnx::Pitch { step: "A".to_string(), alter: None, octave: 2, ext: Default::default() } },
            crate::mnx::StringTuning { string: 6, pitch: crate::mnx::Pitch { step: "E".to_string(), alter: None, octave: 2, ext: Default::default() } },
        ];
        let mut app = crate::gui::MnxEditorApp::default();
        app.start_new_tab(6, 12, 1, tunings);
        let doc = app.parsed_mnx.clone().unwrap();
        let part = doc.parts[0].clone();
        let freq_table = crate::tuning_table::FretboardFrequencyTable::from_doc_part(&doc, &part);

        let mut state = GridLivePlayState::default();
        state.just_play_mode = true;
        state.num_strings = 6;
        state.freq_table = Some(freq_table);
        state.part_copy = Some(part);
        state.synth_sender = Some(engine.sender());
        state.slots[0].enabled = true;
        state.slots[0].is_calibrated = true;
        state.slots[0].calibration = GridCalibration::new_corners(76, 36, 83, 43); // String 1 Col 0..7 = 76..83

        let pad_col5 = 81; // Fret 5 (A4 ~440Hz)
        let pad_col7 = 83; // Fret 7 (B4 ~493.88Hz)

        // 1. Press String 1 Col 5 (Pad 81)
        assert!(state.handle_midi_event(0, 0x90, pad_col5, 100));
        let cmd1 = mixer.pop_command().expect("Expected TriggerString for Col 5");
        match cmd1 {
            SynthCommand::TriggerString { string_idx, freq_hz, .. } => {
                assert_eq!(string_idx, 1);
                assert!((freq_hz - 440.0).abs() < 1.0);
            }
            other => panic!("Unexpected command: {:?}", other),
        }
        assert!(mixer.pop_command().is_none());

        // 2. Press String 1 Col 7 (Pad 83) while Col 5 is still held!
        assert!(state.handle_midi_event(0, 0x90, pad_col7, 100));
        let cmd2 = mixer.pop_command().expect("Expected TriggerString for Col 7");
        match cmd2 {
            SynthCommand::TriggerString { string_idx, freq_hz, .. } => {
                assert_eq!(string_idx, 1);
                assert!((freq_hz - 493.88).abs() < 1.0);
            }
            other => panic!("Unexpected command: {:?}", other),
        }
        assert!(mixer.pop_command().is_none());

        // 3. Release String 1 Col 5 (Pad 81) while Col 7 is STILL SOUNDING!
        assert!(state.handle_midi_event(0, 0x80, pad_col5, 0));
        // MUST NOT send MuteString! Col 7 is still active on String 1!
        assert!(
            mixer.pop_command().is_none(),
            "Releasing older held fret 5 must NOT mute string 1 while fret 7 is sounding!"
        );

        // 4. Release String 1 Col 7 (Pad 83)
        assert!(state.handle_midi_event(0, 0x80, pad_col7, 0));
        let cmd3 = mixer.pop_command().expect("Expected MuteString after all pads on string 1 released");
        match cmd3 {
            SynthCommand::MuteString { string_idx, .. } => {
                assert_eq!(string_idx, 1);
            }
            other => panic!("Unexpected command: {:?}", other),
        }
        assert!(mixer.pop_command().is_none());

        // 5. Test Fallback (Pull-off):
        // Press Col 5, press Col 7, then release Col 7 FIRST.
        // It must fallback and re-trigger Col 5!
        assert!(state.handle_midi_event(0, 0x90, pad_col5, 100));
        let _ = mixer.pop_command();
        assert!(state.handle_midi_event(0, 0x90, pad_col7, 100));
        let _ = mixer.pop_command();

        // Release Col 7:
        assert!(state.handle_midi_event(0, 0x80, pad_col7, 0));
        let cmd_fallback = mixer.pop_command().expect("Expected fallback TriggerString for Col 5");
        match cmd_fallback {
            SynthCommand::TriggerString { string_idx, freq_hz, .. } => {
                assert_eq!(string_idx, 1);
                assert!((freq_hz - 440.0).abs() < 1.0);
            }
            other => panic!("Unexpected command: {:?}", other),
        }
        assert!(mixer.pop_command().is_none());

        // Now release Col 5:
        assert!(state.handle_midi_event(0, 0x80, pad_col5, 0));
        let cmd_mute = mixer.pop_command().expect("Expected MuteString after Col 5 finally released");
        match cmd_mute {
            SynthCommand::MuteString { string_idx, .. } => {
                assert_eq!(string_idx, 1);
            }
            other => panic!("Unexpected command: {:?}", other),
        }
        assert!(mixer.pop_command().is_none());
    }

    #[test]
    fn test_just_play_fret_offset_updates_live_play_state_immediately() {
        use crate::synth::{SynthCommand, SynthEngine};

        let mut mgr = GridInputManager::new();
        mgr.slots[0].enabled = true;
        mgr.slots[0].is_calibrated = true;
        mgr.slots[0].calibration = GridCalibration::new_corners(76, 36, 83, 43);
        mgr.set_fret_offset(0, 0);

        let mut tunings = Vec::new();
        for (idx, (step, oct)) in [("E", 4), ("B", 3), ("G", 3), ("D", 3), ("A", 2), ("E", 2)]
            .iter()
            .enumerate()
        {
            tunings.push(crate::mnx::StringTuning {
                string: (idx + 1) as u8,
                pitch: crate::mnx::Pitch {
                    step: step.to_string(),
                    alter: None,
                    octave: *oct,
                    ext: Default::default(),
                },
            });
        }
        let mut app = crate::gui::MnxEditorApp::default();
        app.start_new_tab(6, 12, 1, tunings);
        let doc = app.parsed_mnx.clone().unwrap();
        let part = doc.parts[0].clone();
        let table = crate::tuning_table::FretboardFrequencyTable::from_doc_part(&doc, &part);
        let (engine, mut mixer) = SynthEngine::new_headless(48_000.0, 2);

        {
            let mut state = mgr.live_play_state.lock().unwrap();
            state.just_play_mode = true;
            state.num_strings = 6;
            state.freq_table = Some(table);
            state.part_copy = Some(part);
            state.synth_sender = Some(engine.sender());
            state.slots = mgr.slots.clone();
        }
        mgr.just_play_mode = true;

        // 1. At fret_offset = 0, top-left pad (note 76 -> string 1, col 0) plays open E4 (~329.63 Hz)
        {
            let mut state = mgr.live_play_state.lock().unwrap();
            assert!(state.handle_midi_event(0, 0x90, 76, 100));
            assert!(state.handle_midi_event(0, 0x80, 76, 0));
        }
        match mixer.pop_command().expect("Expected TriggerString at offset 0") {
            SynthCommand::TriggerString { string_idx, freq_hz, .. } => {
                assert_eq!(string_idx, 1);
                assert!((freq_hz - 329.63).abs() < 1.0, "Expected E4 (~329.63 Hz), got {}", freq_hz);
            }
            other => panic!("Unexpected command: {:?}", other),
        }
        let _ = mixer.pop_command(); // MuteString

        // 2. While Just Play remains ACTIVE (never toggled off!), change fret_offset to 5 (A4 ~440 Hz)
        mgr.set_fret_offset(0, 5);
        assert!(mgr.just_play_mode);

        // 3. Pressing the exact same pad (note 76) must immediately play fret 5 (A4 ~440.0 Hz)!
        {
            let mut state = mgr.live_play_state.lock().unwrap();
            assert!(state.handle_midi_event(0, 0x90, 76, 100));
            assert!(state.handle_midi_event(0, 0x80, 76, 0));
        }
        match mixer.pop_command().expect("Expected TriggerString at offset 5") {
            SynthCommand::TriggerString { string_idx, freq_hz, .. } => {
                assert_eq!(string_idx, 1);
                assert!(
                    (freq_hz - 440.0).abs() < 1.0,
                    "Expected A4 (~440.0 Hz) immediately after set_fret_offset(0, 5), got {}",
                    freq_hz
                );
            }
            other => panic!("Unexpected command: {:?}", other),
        }
    }
}
