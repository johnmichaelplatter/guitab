use crate::mnx::MnxDocument;

use midly::{
    Format, Header, MetaMessage, MidiMessage, Smf, Timing, TrackEvent, TrackEventKind,
    num::{u4, u7, u15, u24, u28},
};
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct MidiOptions {
    pub pitch_bend_range: u8,
    pub string_to_channel: HashMap<u8, u4>,
    pub default_bpm: f64,
    pub ppq: u15,
    pub start_event_idx: Option<usize>,
    pub is_mpe: bool,
    pub is_percussion: bool,
    pub percussion_channel: u4,
}

impl Default for MidiOptions {
    fn default() -> Self {
        Self {
            pitch_bend_range: 2,
            string_to_channel: HashMap::new(), // Populated dynamically if empty
            default_bpm: 120.0,
            ppq: u15::from(480),
            start_event_idx: None,
            is_mpe: false,
            is_percussion: false,
            percussion_channel: u4::from(9), // Channel 10 (0-indexed 9)
        }
    }
}

impl MidiOptions {
    pub fn mpe_default() -> Self {
        Self {
            pitch_bend_range: 48,
            string_to_channel: HashMap::new(),
            default_bpm: 120.0,
            ppq: u15::from(480),
            start_event_idx: None,
            is_mpe: true,
            is_percussion: false,
            percussion_channel: u4::from(9),
        }
    }
}

/// Helper to calculate 14-bit MIDI pitch bend value from semitone difference and pitch bend range
pub fn calculate_pitch_bend(semitone_diff: f32, pb_range: u8) -> u16 {
    let range = pb_range.max(1) as f32;
    (8192.0 + (semitone_diff / range) * 8192.0)
        .round()
        .clamp(0.0, 16383.0) as u16
}

/// Send MPE Configuration Message (MCM) on Master Channel 1 (0-indexed channel 0)
pub fn send_mpe_configuration(out_conn: &mut midir::MidiOutputConnection, member_channels: u8) {
    let messages = [
        [0xB0, 101, 0],             // RPN MSB: 0
        [0xB0, 100, 6],             // RPN LSB: 6 (MPE Configuration)
        [0xB0, 6, member_channels], // Data Entry MSB: number of member channels
        [0xB0, 38, 0],              // Data Entry LSB: 0
        [0xB0, 101, 127],           // Null RPN MSB
        [0xB0, 100, 127],           // Null RPN LSB
    ];
    for msg in messages.iter() {
        let _ = out_conn.send(msg);
    }
}

#[derive(Debug, Clone)]
pub struct PlaybackEvent {
    pub delta_ticks: u32,
    pub kind: PlaybackEventKind,
}

#[derive(Debug, Clone)]
pub enum PlaybackEventKind {
    Tempo(u32),
    Midi { channel: u4, message: MidiMessage },
    /// NoteOff for a Let Ring (`L.R.`) note still sustaining at the end of the track.
    /// Written immediately at `EndOfTrack` for `.mid` SMF export, but deferred during live
    /// playback until the natural ring-out tail finishes (or Stop is pressed).
    DeferredNoteOff { channel: u4, key: u7 },
    Synth(crate::synth::SynthCommand),
    EventMarker(usize),
    EndOfTrack,
}

/// Minimum and maximum signed MIDI-vs-Internal-Synth latency compensation offset (ms).
pub const MIN_MIDI_SYNC_OFFSET_MS: i32 = -150;
pub const MAX_MIDI_SYNC_OFFSET_MS: i32 = 150;

/// Machine-local audio/MIDI sync calibration stored per MIDI output port name
/// (`~/.config/guitab/audio_sync.yaml` or `%APPDATA%/guitab/audio_sync.yaml`).
///
/// Sign convention:
/// - Positive `+N ms`: External MIDI sounds `N ms` *late* relative to Internal Synth
///   (e.g., IAC -> DAW softsynth buffer), so playback leads MIDI by `N ms` (delays Internal Synth).
/// - Negative `-N ms`: External MIDI sounds `N ms` *early* relative to Internal Synth
///   (e.g., low-latency hardware synth vs. large audio buffer), so playback delays MIDI by `N ms`.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AudioSyncConfig {
    #[serde(default)]
    pub midi_port_offsets_ms: std::collections::BTreeMap<String, i32>,
}

impl AudioSyncConfig {
    pub fn offset_ms_for_port(&self, port_name: &str) -> i32 {
        self.midi_port_offsets_ms
            .get(port_name)
            .copied()
            .unwrap_or(0)
            .clamp(MIN_MIDI_SYNC_OFFSET_MS, MAX_MIDI_SYNC_OFFSET_MS)
    }

    pub fn set_offset_ms_for_port(&mut self, port_name: &str, offset_ms: i32) {
        let clamped = offset_ms.clamp(MIN_MIDI_SYNC_OFFSET_MS, MAX_MIDI_SYNC_OFFSET_MS);
        if clamped == 0 {
            self.midi_port_offsets_ms.remove(port_name);
        } else {
            self.midi_port_offsets_ms
                .insert(port_name.to_string(), clamped);
        }
    }

    pub fn default_config_path() -> Option<std::path::PathBuf> {
        #[cfg(not(target_os = "windows"))]
        if let Ok(home) = std::env::var("HOME") {
            return Some(
                std::path::Path::new(&home)
                    .join(".config")
                    .join("guitab")
                    .join("audio_sync.yaml"),
            );
        }
        #[cfg(target_os = "windows")]
        if let Ok(appdata) = std::env::var("APPDATA") {
            return Some(
                std::path::Path::new(&appdata)
                    .join("guitab")
                    .join("audio_sync.yaml"),
            );
        }
        None
    }

    pub fn load_from_path(path: &std::path::Path) -> Self {
        let Ok(contents) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        let mut cfg: Self = serde_saphyr::from_str(&contents).unwrap_or_default();
        for val in cfg.midi_port_offsets_ms.values_mut() {
            *val = (*val).clamp(MIN_MIDI_SYNC_OFFSET_MS, MAX_MIDI_SYNC_OFFSET_MS);
        }
        cfg.midi_port_offsets_ms.retain(|_, v| *v != 0);
        cfg
    }

    pub fn save_to_path(&self, path: &std::path::Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create config directory: {}", e))?;
        }
        let yaml = serde_saphyr::to_string(self)
            .map_err(|e| format!("Failed to serialize audio sync config: {}", e))?;
        crate::rebar::atomic_write_file(path, yaml.as_bytes())
    }

    pub fn load_default() -> Self {
        if cfg!(test) {
            return Self::default();
        }
        Self::default_config_path()
            .map(|p| Self::load_from_path(&p))
            .unwrap_or_default()
    }

    pub fn save_default(&self) -> Result<(), String> {
        if cfg!(test) {
            return Ok(());
        }
        let Some(path) = Self::default_config_path() else {
            return Err("Could not resolve config directory".to_string());
        };
        self.save_to_path(&path)
    }
}

#[derive(Debug, Clone)]
pub struct PartMidiConfig {
    pub part_idx: usize,
    pub port_index: usize,
    pub pitch_bend_range: u8,
    pub string_to_channel: HashMap<u8, u4>,
    pub is_mpe: bool,
    pub is_percussion: bool,
    pub percussion_channel: u4,
    pub use_internal_synth: bool,
    pub use_external_midi: bool,
    pub midi_sync_offset_ms: i32,
}

#[derive(Debug, Clone)]
pub struct TimedMultiPartEvent {
    pub time_us: u64,
    pub kind: MultiPartPlaybackEventKind,
}

/// Configuration for the live 120 BPM Sync Test pulse comparing Internal Synth vs. External MIDI.
#[derive(Debug, Clone)]
pub struct SyncTestConfig {
    pub port_index: usize,
    pub part_idx: usize,
    pub is_percussion: bool,
    pub midi_channel: u4,
    pub midi_note: u7,
    pub freq_hz: f64,
    pub gm_drum_note: u8,
    pub is_mpe: bool,
    pub member_channels: u8,
    pub pb_range: u8,
}

#[derive(Debug, Clone)]
pub struct MultiPartPlaybackEvent {
    pub delta_ticks: u32,
    pub kind: MultiPartPlaybackEventKind,
}

#[derive(Debug, Clone)]
pub enum MultiPartPlaybackEventKind {
    Tempo(u32),
    Midi {
        port_index: usize,
        channel: u4,
        message: MidiMessage,
    },
    DeferredNoteOff {
        port_index: usize,
        channel: u4,
        key: u7,
    },
    Synth(crate::synth::SynthCommand),
    PartEventMarker {
        part_idx: usize,
        event_idx: usize,
    },
    EndOfTrack,
}

#[derive(Debug, Clone)]
struct InternalAbsoluteEvent {
    time_ticks: u32,
    kind: InternalEventKind,
}

#[derive(Debug, Clone)]
enum InternalEventKind {
    Tempo(u32),
    Midi { channel: u4, message: MidiMessage },
    DeferredNoteOff { channel: u4, key: u7 },
    Synth(crate::synth::SynthCommand),
    EventMarker(usize),
    EndOfTrack,
}

pub struct PlaybackTrackGenerator<'a> {
    doc: &'a MnxDocument,
    options: MidiOptions,
    abs_events: Vec<InternalAbsoluteEvent>,
    ppq: f64,
}

impl<'a> PlaybackTrackGenerator<'a> {
    pub fn new(doc: &'a MnxDocument, options: MidiOptions) -> Self {
        let ppq = u16::from(options.ppq) as f64;
        Self {
            doc,
            options,
            abs_events: Vec::new(),
            ppq,
        }
    }



    fn setup_channels_and_mpe(&mut self, num_strings: u8) {
        if self.options.string_to_channel.is_empty() {
            for s in 1..=num_strings {
                if self.options.is_mpe {
                    let ch = ((s - 1) % 15 + 1) as u8;
                    self.options.string_to_channel.insert(s, u4::from(ch));
                } else {
                    let ch = (s - 1) % 16;
                    let ch = if ch == 9 { (ch + 1) % 16 } else { ch };
                    self.options.string_to_channel.insert(s, u4::from(ch));
                }
            }
        }

        if self.options.is_mpe {
            let member_channels = num_strings.min(15);
            let mpe_ccs = [
                (101, 0),
                (100, 6),
                (6, member_channels),
                (38, 0),
                (101, 127),
                (100, 127),
            ];
            for (cc, val) in mpe_ccs {
                self.abs_events.push(InternalAbsoluteEvent {
                    time_ticks: 0,
                    kind: InternalEventKind::Midi {
                        channel: u4::from(0),
                        message: MidiMessage::Controller {
                            controller: u7::from(cc),
                            value: u7::from(val),
                        },
                    },
                });
            }
        }

        for &ch in self.options.string_to_channel.values() {
            let pb_range = self.options.pitch_bend_range.min(127);
            let pb_ccs = [
                (101, 0),
                (100, 0),
                (6, pb_range),
                (38, 0),
                (101, 127),
                (100, 127),
            ];
            for (cc, val) in pb_ccs {
                self.abs_events.push(InternalAbsoluteEvent {
                    time_ticks: 0,
                    kind: InternalEventKind::Midi {
                        channel: ch,
                        message: MidiMessage::Controller {
                            controller: u7::from(cc),
                            value: u7::from(val),
                        },
                    },
                });
            }
        }
    }

    fn compute_event_schedule(
        &self,
        part: &crate::mnx::Part,
        flattened_measures: &[usize],
    ) -> (Vec<u32>, HashMap<(usize, usize, usize), (u32, u32)>) {
        let mut measure_start_ticks = Vec::with_capacity(flattened_measures.len());
        let mut cur_measure_start = 0;
        for &m_idx in flattened_measures {
            measure_start_ticks.push(cur_measure_start);
            let measure = &part.measures[m_idx];
            let mut max_seq_dur = 0;
            for seq in &measure.sequences {
                let mut seq_dur = 0;
                let mut events_scaled = Vec::new();
                walk_events_with_scaling(&seq.content, &mut events_scaled, 1.0);
                for (event, scale) in events_scaled {
                    if scale > 0.0 {
                        let beats = crate::validate::duration_to_quarter_beats(&event.duration);
                        seq_dur += ((beats * scale) * self.ppq).round() as u32;
                    }
                }
                max_seq_dur = max_seq_dur.max(seq_dur);
            }
            cur_measure_start += max_seq_dur;
        }

        struct VoiceEvent {
            fm_idx: usize,
            s_idx: usize,
            e_idx: usize,
            is_grace: bool,
            nominal_start: u32,
            nominal_dur: u32,
        }

        let max_seqs = part
            .measures
            .iter()
            .map(|m| m.sequences.len())
            .max()
            .unwrap_or(0);
        let mut schedule_map = HashMap::new();

        for s_idx in 0..max_seqs {
            let mut voice_events: Vec<VoiceEvent> = Vec::new();
            for (fm_idx, &m_idx) in flattened_measures.iter().enumerate() {
                let measure = &part.measures[m_idx];
                if let Some(seq) = measure.sequences.get(s_idx) {
                    let m_start = measure_start_ticks[fm_idx];
                    let mut seq_offset = 0;
                    let mut events_scaled = Vec::new();
                    walk_events_with_scaling(&seq.content, &mut events_scaled, 1.0);
                    for (e_idx, (event, scale)) in events_scaled.into_iter().enumerate() {
                        let is_grace = scale == 0.0;
                        let nominal_dur = if is_grace {
                            40
                        } else {
                            let beats = crate::validate::duration_to_quarter_beats(&event.duration);
                            ((beats * scale) * self.ppq).round() as u32
                        };
                        let nominal_start = m_start + seq_offset;
                        if !is_grace {
                            seq_offset += nominal_dur;
                        }
                        voice_events.push(VoiceEvent {
                            fm_idx,
                            s_idx,
                            e_idx,
                            is_grace,
                            nominal_start,
                            nominal_dur,
                        });
                    }
                }
            }

            let n = voice_events.len();
            let mut actual_start: Vec<u32> = voice_events.iter().map(|e| e.nominal_start).collect();
            let mut actual_dur: Vec<u32> = voice_events.iter().map(|e| e.nominal_dur).collect();

            let mut i = 0;
            while i < n {
                if voice_events[i].is_grace {
                    let g_start = i;
                    while i < n && voice_events[i].is_grace {
                        i += 1;
                    }
                    let g_end = i;
                    let grace_count = (g_end - g_start) as u32;
                    let total_grace = grace_count * 40;

                    if g_end < n {
                        let target_nominal_start = voice_events[g_end].nominal_start;
                        let target_nominal_end =
                            target_nominal_start + voice_events[g_end].nominal_dur;

                        let (grace_start, target_start, target_dur) = if g_start > 0 {
                            let prior_idx = g_start - 1;
                            let prior_start = actual_start[prior_idx];
                            let prior_dur = actual_dur[prior_idx];
                            let min_prior_dur = 20.min(prior_dur);
                            let desired_grace_start =
                                target_nominal_start.saturating_sub(total_grace);

                            if desired_grace_start >= prior_start + min_prior_dur {
                                actual_dur[prior_idx] =
                                    (desired_grace_start - prior_start).min(prior_dur);
                                (
                                    desired_grace_start,
                                    target_nominal_start,
                                    voice_events[g_end].nominal_dur,
                                )
                            } else {
                                actual_dur[prior_idx] = min_prior_dur;
                                let g_st = prior_start + min_prior_dur;
                                let t_st = g_st + total_grace;
                                let t_dur = target_nominal_end
                                    .saturating_sub(t_st)
                                    .max(20.min(voice_events[g_end].nominal_dur));
                                (g_st, t_st, t_dur)
                            }
                        } else {
                            let g_st = target_nominal_start;
                            let t_st = g_st + total_grace;
                            let t_dur = target_nominal_end
                                .saturating_sub(t_st)
                                .max(20.min(voice_events[g_end].nominal_dur));
                            (g_st, t_st, t_dur)
                        };

                        for (k, g_idx) in (g_start..g_end).enumerate() {
                            actual_start[g_idx] = grace_start + (k as u32) * 40;
                            actual_dur[g_idx] = 40;
                        }
                        actual_start[g_end] = target_start;
                        actual_dur[g_end] = target_dur;
                    } else {
                        for (k, g_idx) in (g_start..g_end).enumerate() {
                            actual_start[g_idx] =
                                voice_events[g_idx].nominal_start + (k as u32) * 40;
                            actual_dur[g_idx] = 40;
                        }
                    }
                } else {
                    i += 1;
                }
            }

            for (idx, ev) in voice_events.iter().enumerate() {
                schedule_map.insert(
                    (ev.fm_idx, ev.s_idx, ev.e_idx),
                    (actual_start[idx], actual_dur[idx]),
                );
            }
        }

        (measure_start_ticks, schedule_map)
    }

    fn find_start_offset(
        &self,
        part: &crate::mnx::Part,
        start_event: usize,
        flattened_measures: &[usize],
        raw_event_idx_map: &[Vec<Vec<usize>>],
        schedule_map: &HashMap<(usize, usize, usize), (u32, u32)>,
    ) -> u32 {
        for (fm_idx, &m_idx) in flattened_measures.iter().enumerate() {
            let measure = &part.measures[m_idx];
            for (s_idx, seq) in measure.sequences.iter().enumerate() {
                let mut events_scaled = Vec::new();
                walk_events_with_scaling(&seq.content, &mut events_scaled, 1.0);
                for (e_idx, _) in events_scaled.into_iter().enumerate() {
                    let raw_idx = raw_event_idx_map[m_idx][s_idx][e_idx];
                    if raw_idx == start_event {
                        if let Some(&(st, _dur)) = schedule_map.get(&(fm_idx, s_idx, e_idx)) {
                            return st;
                        }
                    }
                }
            }
        }
        0
    }

    fn process_events(
        &mut self,
        part: &crate::mnx::Part,
        start_tick_offset: u32,
        flattened_measures: &[usize],
        raw_event_idx_map: &[Vec<Vec<usize>>],
        measure_start_ticks: &[u32],
        schedule_map: &HashMap<(usize, usize, usize), (u32, u32)>,
    ) {
        let freq_table =
            crate::tuning_table::FretboardFrequencyTable::from_doc_part(self.doc, part);
        let mut string_notes_timeline: std::collections::HashMap<u8, Vec<(u32, f64)>> =
            std::collections::HashMap::new();
        for (fm_idx, &m_idx) in flattened_measures.iter().enumerate() {
            let measure = &part.measures[m_idx];
            for (s_idx, seq) in measure.sequences.iter().enumerate() {
                let mut events_scaled = Vec::new();
                walk_events_with_scaling(&seq.content, &mut events_scaled, 1.0);
                for (e_idx, (event, _scale)) in events_scaled.into_iter().enumerate() {
                    let event_start = schedule_map
                        .get(&(fm_idx, s_idx, e_idx))
                        .map(|&(st, _)| st)
                        .unwrap_or(0);
                    for note in &event.notes {
                        if note.muted.unwrap_or(false)
                            || note
                                .harmonic
                                .as_ref()
                                .and_then(|h| h.sounding_note.muted)
                                .unwrap_or(false)
                        {
                            continue;
                        }
                        let string_opt = note
                            .string
                            .or_else(|| note.harmonic.as_ref().and_then(|h| h.sounding_note.string));
                        if let Some(string) = string_opt {
                            let midi_frac_opt = freq_table.note_to_midi_note_number(part, note);
                            if let Some(midi_frac) = midi_frac_opt {
                                string_notes_timeline
                                    .entry(string)
                                    .or_default()
                                    .push((event_start, midi_frac));
                            }
                        }
                    }
                }
            }
        }

        let mut all_note_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
        for m in &part.measures {
            for seq in &m.sequences {
                for ev in seq.flattened_events() {
                    for n in &ev.notes {
                        if let Some(id) = &n.id {
                            all_note_ids.insert(id.clone());
                        }
                        if let Some(h) = &n.harmonic {
                            if let Some(id) = &h.sounding_note.id {
                                all_note_ids.insert(id.clone());
                            }
                        }
                    }
                }
            }
        }

        let mut pending_ties: std::collections::HashMap<String, (midly::num::u4, u8)> =
            std::collections::HashMap::new();
        let mut ringing_notes_by_string: std::collections::HashMap<u8, (midly::num::u4, u8)> =
            std::collections::HashMap::new();
        let mut slur_target_note_ids: std::collections::HashSet<String> =
            std::collections::HashSet::new();
        let mut slur_target_event_strings: std::collections::HashMap<
            String,
            std::collections::HashSet<u8>,
        > = std::collections::HashMap::new();
        let mut final_ticks = 0;
        let mut current_bpm;

        let mut tempo_at_start = self.options.default_bpm;
        
        // Scan to find tempo at start_tick_offset
        for (fm_idx, &m_idx) in flattened_measures.iter().enumerate() {
            if m_idx < self.doc.global.measures.len() {
                let gm = &self.doc.global.measures[m_idx];
                let parse_pos = |loc: &Option<crate::mnx::Position>| -> f64 {
                    loc.as_ref().map(|p| p.to_quarter_beats()).unwrap_or(0.0)
                };
                let m_start = measure_start_ticks[fm_idx];
                for tempo in &gm.tempos {
                    let offset_beats = parse_pos(&tempo.location);
                    let tempo_ticks = m_start + (offset_beats * self.options.ppq.as_int() as f64) as u32;
                    if tempo_ticks <= start_tick_offset {
                        tempo_at_start = tempo.bpm * crate::validate::duration_to_quarter_beats(&tempo.value);
                    }
                }
            }
        }

        self.abs_events.push(InternalAbsoluteEvent {
            time_ticks: 0,
            kind: InternalEventKind::Tempo((60_000_000.0 / tempo_at_start).round() as u32),
        });
        current_bpm = tempo_at_start;

        for (fm_idx, &m_idx) in flattened_measures.iter().enumerate() {
            let measure = &part.measures[m_idx];
            let current_time_ticks = measure_start_ticks[fm_idx];
            
            if m_idx < self.doc.global.measures.len() {
                let gm = &self.doc.global.measures[m_idx];
                
                // Helper to parse location
                let parse_loc = |loc: &Option<String>| -> f64 {
                    if let Some(s) = loc {
                        if let Some((n, d)) = s.split_once('/') {
                            if let (Ok(num), Ok(den)) = (n.parse::<f64>(), d.parse::<f64>()) {
                                if den > 0.0 { return (num / den) * 4.0; }
                            }
                        }
                    }
                    0.0
                };
                let parse_pos = |loc: &Option<crate::mnx::Position>| -> f64 {
                    loc.as_ref().map(|p| p.to_quarter_beats()).unwrap_or(0.0)
                };

                for tempo in &gm.tempos {
                    let offset_beats = parse_pos(&tempo.location);
                    let tempo_ticks = current_time_ticks + (offset_beats * self.options.ppq.as_int() as f64) as u32;
                    let eff_bpm = tempo.bpm * crate::validate::duration_to_quarter_beats(&tempo.value);
                    
                    if tempo_ticks > start_tick_offset && eff_bpm != current_bpm {
                        current_bpm = eff_bpm;
                        let event_start_ticks = tempo_ticks.saturating_sub(start_tick_offset);
                        let micros_per_beat = (60_000_000.0 / current_bpm).round() as u32;
                        self.abs_events.push(InternalAbsoluteEvent {
                            time_ticks: event_start_ticks,
                            kind: InternalEventKind::Tempo(micros_per_beat),
                        });
                    }
                }

                for tc in &gm.tempo_changes {
                    let start_offset = parse_loc(&tc.location);
                    let start_ticks = current_time_ticks + (start_offset * self.options.ppq.as_int() as f64) as u32;
                    
                    if start_ticks >= start_tick_offset {
                        // find target
                        let mut target_bpm = current_bpm;
                        let mut target_ticks = start_ticks + self.options.ppq.as_int() as u32; // fallback 1 beat
                        if let Some(tid) = &tc.target {
                            let mut found = false;
                            for (fm2, &m2) in flattened_measures.iter().enumerate() {
                                if m2 < self.doc.global.measures.len() {
                                    for t in &self.doc.global.measures[m2].tempos {
                                        if t.id.as_ref() == Some(tid) {
                                            let off = parse_pos(&t.location);
                                            target_ticks = measure_start_ticks[fm2] + (off * self.options.ppq.as_int() as f64) as u32;
                                            target_bpm = t.bpm * crate::validate::duration_to_quarter_beats(&t.value);
                                            found = true;
                                            break;
                                        }
                                    }
                                }
                                if found { break; }
                            }
                        }
                        
                        let duration_ticks = target_ticks.saturating_sub(start_ticks).max(1);
                        let start_bpm = current_bpm;
                        let bpm_diff = target_bpm - start_bpm;
                        
                        let curve_editor = if let Some(bend_str) = &tc.bend {
                            Some(crate::curve_editor::parse_bend_string(
                                bend_str,
                                eframe::egui::Rect::from_min_size(
                                    eframe::egui::pos2(0.0, 0.0),
                                    eframe::egui::vec2(100.0, 100.0),
                                ),
                            ))
                        } else { None };
                        
                        let num_samples = 32.min(duration_ticks as usize);
                        for i in 1..=num_samples {
                            let progress = i as f64 / num_samples as f64;
                            let tick_offset = ((duration_ticks as f64) * progress) as u32;
                            let ev_ticks = start_ticks + tick_offset;
                            
                            let mut interp_prog = progress;
                            if let Some(ce) = &curve_editor {
                                let y_screen = ce.sample_y_at_x((progress * 100.0) as f32);
                                let y_norm = (100.0 - y_screen).clamp(0.0, 100.0);
                                interp_prog = (y_norm / 100.0) as f64;
                            }
                            
                            let cur_bpm = start_bpm + bpm_diff * interp_prog;
                            if ev_ticks > start_tick_offset {
                                let ev_start = ev_ticks.saturating_sub(start_tick_offset);
                                let micros_per_beat = (60_000_000.0 / cur_bpm).round() as u32;
                                self.abs_events.push(InternalAbsoluteEvent {
                                    time_ticks: ev_start,
                                    kind: InternalEventKind::Tempo(micros_per_beat),
                                });
                            }
                        }
                        // Set current_bpm to target
                        current_bpm = target_bpm;
                    }
                }
            }

            for (s_idx, seq) in measure.sequences.iter().enumerate() {
                let mut events_scaled = Vec::new();
                walk_events_with_scaling(&seq.content, &mut events_scaled, 1.0);
                for (e_idx, (event, _scale)) in events_scaled.into_iter().enumerate() {
                    let &(effective_start_ticks, duration_ticks) = schedule_map
                        .get(&(fm_idx, s_idx, e_idx))
                        .unwrap_or(&(0, 0));
                    let raw_idx = raw_event_idx_map[m_idx][s_idx][e_idx];

                    if effective_start_ticks >= start_tick_offset {
                        let event_start_ticks = effective_start_ticks.saturating_sub(start_tick_offset);
                        final_ticks = final_ticks.max(event_start_ticks + duration_ticks);

                        self.abs_events.push(InternalAbsoluteEvent {
                            time_ticks: event_start_ticks,
                            kind: InternalEventKind::EventMarker(raw_idx),
                        });

                        let mut arp_dir = None;
                        if let Some(arpeggios) = &measure.arpeggios {
                            let first_id = event
                                .notes
                                .first()
                                .and_then(|n| n.id.as_deref())
                                .unwrap_or("");
                            let last_id = event
                                .notes
                                .last()
                                .and_then(|n| n.id.as_deref())
                                .unwrap_or("");
                            for arp in arpeggios {
                                if arp.span.start == first_id && arp.span.end == last_id {
                                    arp_dir = arp.direction.clone();
                                    break;
                                }
                            }
                        }
                        let num_notes = event
                            .notes
                            .iter()
                            .filter(|n| {
                                let s = n.string.or_else(|| {
                                    n.harmonic
                                        .as_ref()
                                        .and_then(|h| h.sounding_note.string)
                                });
                                s.is_some() && (n.fret.is_some() || n.harmonic.is_some())
                            })
                            .count();
                        let total_strum_delay_ticks = (0.125 * (self.ppq as f64)).round() as u32; // 32nd note
                        let strum_delay_per_note = if num_notes > 1 {
                            total_strum_delay_ticks.min(duration_ticks / 2) / (num_notes as u32 - 1)
                        } else {
                            0
                        };

                        let mut ordered_notes = Vec::new();
                        for (i, note) in event.notes.iter().enumerate() {
                            if note.muted.unwrap_or(false)
                                || note
                                    .harmonic
                                    .as_ref()
                                    .and_then(|h| h.sounding_note.muted)
                                    .unwrap_or(false)
                            {
                                continue;
                            }
                            let string_opt = note
                                .string
                                .or_else(|| note.harmonic.as_ref().and_then(|h| h.sounding_note.string));
                            if let Some(string) = string_opt {
                                if note.fret.is_some() || note.harmonic.is_some() {
                                    ordered_notes.push((i, note, string));
                                }
                            }
                        }
                        if arp_dir.as_deref() == Some("up") {
                            ordered_notes.sort_by(|a, b| b.2.cmp(&a.2));
                        } else if arp_dir.as_deref() == Some("down") {
                            ordered_notes.sort_by(|a, b| a.2.cmp(&b.2));
                        }

                        for (strum_idx, (_idx, note, string)) in
                            ordered_notes.into_iter().enumerate()
                        {
                            let mut note_start_ticks = event_start_ticks;
                            if arp_dir.is_some() {
                                note_start_ticks += (strum_idx as u32) * strum_delay_per_note;
                            }

                            let default_ch = if self.options.is_mpe {
                                u4::from(((string - 1) % 15 + 1) as u8)
                            } else {
                                u4::from((string - 1) % 16)
                            };
                            let channel = self
                                .options
                                .string_to_channel
                                .get(&string)
                                .copied()
                                .unwrap_or(default_ch);

                            let midi_note_frac_opt = freq_table.note_to_midi_note_number(part, note);

                            if let Some(midi_note_frac) = midi_note_frac_opt {
                                let base_note = midi_note_frac.round() as u8;
                                let semitone_diff =
                                    (midi_note_frac - (base_note as f64)) as f32;
                                let pitch_bend_val = calculate_pitch_bend(
                                    semitone_diff,
                                    self.options.pitch_bend_range,
                                );

                                let bend_str_opt = note.bend.as_ref().or_else(|| {
                                    note.harmonic
                                        .as_ref()
                                        .and_then(|h| h.sounding_note.bend.as_ref())
                                });
                                let bend_editor = if let Some(bend_str) = bend_str_opt {
                                    Some(crate::curve_editor::parse_bend_string(
                                        bend_str,
                                        eframe::egui::Rect::from_min_size(
                                            eframe::egui::pos2(0.0, 0.0),
                                            eframe::egui::vec2(100.0, 100.0),
                                        ),
                                    ))
                                } else {
                                    None
                                };

                                let has_slide = note.slide.is_some()
                                    || note
                                        .harmonic
                                        .as_ref()
                                        .map_or(false, |h| h.sounding_note.slide.is_some());
                                let mut has_forward_slide = false;
                                let mut slide_target_midi_frac = 0.0;
                                if has_slide {
                                    has_forward_slide = true;
                                    if let Some(timeline) = string_notes_timeline.get(&string) {
                                        for &(t, midi_frac) in timeline {
                                            if t > effective_start_ticks {
                                                slide_target_midi_frac = midi_frac;
                                                break;
                                            }
                                        }
                                    }
                                }

                                let note_id_opt = note.id.as_ref().or_else(|| {
                                    note.harmonic
                                        .as_ref()
                                        .and_then(|h| h.sounding_note.id.as_ref())
                                });
                                let is_tied = note_id_opt
                                    .map_or(false, |id| pending_ties.contains_key(id));

                                if !is_tied {
                                    if let Some((prev_ch, prev_note_val)) = ringing_notes_by_string.remove(&string) {
                                        self.abs_events.push(InternalAbsoluteEvent {
                                            time_ticks: note_start_ticks,
                                            kind: InternalEventKind::Midi {
                                                channel: prev_ch,
                                                message: MidiMessage::NoteOff {
                                                    key: u7::from(prev_note_val.min(127)),
                                                    vel: u7::from(64),
                                                },
                                            },
                                        });
                                    }
                                }

                                let (ch, note_val) = if is_tied {
                                    let id = note_id_opt.unwrap();
                                    pending_ties.remove(id).unwrap()
                                } else {
                                    let exact_freq_hz =
                                        440.0 * 2.0_f64.powf((midi_note_frac - 69.0) / 12.0);
                                    let is_accented = event
                                        .markings
                                        .as_ref()
                                        .map_or(false, |m| m.accent.is_some());
                                    let velocity = if is_accented { 127 } else { 100 };
                                    let vel_norm = (velocity as f32 / 127.0).clamp(0.05, 1.0);
                                    let is_palm_muted = event.ext.text_markings.iter().any(|tm| {
                                        let up = tm.text.trim().to_ascii_uppercase();
                                        up == "P.M." || up == "PM" || up.starts_with("P.M")
                                    });
                                    let palm_mute = if is_palm_muted { 0.72 } else { 0.0 };

                                    let is_slurred_into = note_id_opt
                                        .map_or(false, |id| slur_target_note_ids.remove(id))
                                        || event
                                            .id
                                            .as_ref()
                                            .and_then(|eid| slur_target_event_strings.get_mut(eid))
                                            .map_or(false, |set| set.remove(&string));

                                    if is_slurred_into {
                                        self.abs_events.push(InternalAbsoluteEvent {
                                            time_ticks: note_start_ticks,
                                            kind: InternalEventKind::Synth(
                                                crate::synth::SynthCommand::SlurString {
                                                    string_idx: string,
                                                    new_freq_hz: exact_freq_hz,
                                                    hammer_energy: vel_norm * 0.75,
                                                },
                                            ),
                                        });
                                    } else {
                                        let (trig_freq_hz, harm_node) = if note.harmonic.is_some() {
                                            (exact_freq_hz * 0.5, Some(2))
                                        } else {
                                            (exact_freq_hz, None)
                                        };
                                        let pluck_pos = part
                                            .ext
                                            .synth_preset
                                            .as_ref()
                                            .map(|p| p.string_params.pluck_pos)
                                            .unwrap_or(0.18);
                                        self.abs_events.push(InternalAbsoluteEvent {
                                            time_ticks: note_start_ticks,
                                            kind: InternalEventKind::Synth(
                                                crate::synth::SynthCommand::TriggerString {
                                                    string_idx: string,
                                                    freq_hz: trig_freq_hz,
                                                    velocity: vel_norm,
                                                    pluck_pos,
                                                    palm_mute,
                                                    harmonic_node: harm_node,
                                                },
                                            ),
                                        });
                                    }

                                    self.abs_events.push(InternalAbsoluteEvent {
                                        time_ticks: note_start_ticks,
                                        kind: InternalEventKind::Midi {
                                            channel,
                                            message: MidiMessage::PitchBend {
                                                bend: midly::PitchBend(midly::num::u14::from(
                                                    pitch_bend_val,
                                                )),
                                            },
                                        },
                                    });

                                    if let Some(editor) = &bend_editor {
                                        let num_samples = 32;
                                        for i in 1..=num_samples {
                                            let progress = i as f32 / num_samples as f32;
                                            let tick_offset =
                                                ((duration_ticks as f32) * progress) as u32;
                                            // Normalized X is 0.0 to 100.0 for the evaluator
                                            // sample_y_at_x returns 0.0 (top) to 100.0 (bottom) because the editor rect was 0.0 to 100.0
                                            let y_screen =
                                                editor.sample_y_at_x(progress * 100.0);
                                            let y_norm = (100.0 - y_screen).clamp(0.0, 100.0); // invert so 100.0 is MAX bend
                                            let bend_semitones = (y_norm / 100.0)
                                                * (self.options.pitch_bend_range as f32);

                                            let total_bend_val = calculate_pitch_bend(
                                                semitone_diff + bend_semitones,
                                                self.options.pitch_bend_range,
                                            );

                                            self.abs_events.push(InternalAbsoluteEvent {
                                                time_ticks: note_start_ticks + tick_offset,
                                                kind: InternalEventKind::Midi {
                                                    channel,
                                                    message: MidiMessage::PitchBend {
                                                        bend: midly::PitchBend(
                                                            midly::num::u14::from(
                                                                total_bend_val,
                                                            ),
                                                        ),
                                                    },
                                                },
                                            });

                                            let bent_freq_hz = exact_freq_hz
                                                * 2.0_f64.powf((bend_semitones as f64) / 12.0);
                                            self.abs_events.push(InternalAbsoluteEvent {
                                                time_ticks: note_start_ticks + tick_offset,
                                                kind: InternalEventKind::Synth(
                                                    crate::synth::SynthCommand::SlideString {
                                                        string_idx: string,
                                                        target_freq_hz: bent_freq_hz,
                                                        glide_samples: 384,
                                                    },
                                                ),
                                            });
                                        }
                                    } else if has_forward_slide && slide_target_midi_frac != 0.0
                                    {
                                        let num_samples = 32;
                                        let total_dist =
                                            (slide_target_midi_frac - midi_note_frac) as f32;
                                        let clipped_dist = total_dist.clamp(
                                            -(self.options.pitch_bend_range as f32),
                                            self.options.pitch_bend_range as f32,
                                        );

                                        // Instantiate the exact curve from the user's screenshot for the slide
                                        // Starts flat at bottom-left (0,0), handle pulled 50% to the right (50,0). Ends top-right (100,100).
                                        let slide_editor = crate::curve_editor::MonotonicCurveEditor::from_svg_path_normalized(
                                            "M 0.0 0.0 C 50.0 0.0 100.0 100.0 100.0 100.0",
                                            eframe::egui::Rect::from_min_max(eframe::egui::pos2(0.0, 0.0), eframe::egui::pos2(100.0, 100.0))
                                        );

                                        for i in 1..=num_samples {
                                            let progress = i as f32 / num_samples as f32;
                                            let tick_offset =
                                                ((duration_ticks as f32) * progress) as u32;

                                            // Evaluate the bezier curve
                                            let y_screen =
                                                slide_editor.sample_y_at_x(progress * 100.0);
                                            // y_screen goes from 100.0 (bottom) to 0.0 (top)
                                            // We want normalized progression from 0.0 to 1.0
                                            let curve_progress = (100.0 - y_screen) / 100.0;
                                            let curve_progress = curve_progress.clamp(0.0, 1.0);

                                            let bend_semitones = clipped_dist * curve_progress;
                                            let total_bend_val = calculate_pitch_bend(
                                                semitone_diff + bend_semitones,
                                                self.options.pitch_bend_range,
                                            );

                                            self.abs_events.push(InternalAbsoluteEvent {
                                                time_ticks: note_start_ticks + tick_offset,
                                                kind: InternalEventKind::Midi {
                                                    channel,
                                                    message: MidiMessage::PitchBend {
                                                        bend: midly::PitchBend(
                                                            midly::num::u14::from(
                                                                total_bend_val,
                                                            ),
                                                        ),
                                                    },
                                                },
                                            });

                                            let unclipped_semitones =
                                                (slide_target_midi_frac - midi_note_frac)
                                                    * (curve_progress as f64);
                                            let slid_freq_hz = exact_freq_hz
                                                * 2.0_f64.powf(unclipped_semitones / 12.0);
                                            self.abs_events.push(InternalAbsoluteEvent {
                                                time_ticks: note_start_ticks + tick_offset,
                                                kind: InternalEventKind::Synth(
                                                    crate::synth::SynthCommand::SlideString {
                                                        string_idx: string,
                                                        target_freq_hz: slid_freq_hz,
                                                        glide_samples: 384,
                                                    },
                                                ),
                                            });
                                        }
                                    }

                                    self.abs_events.push(InternalAbsoluteEvent {
                                        time_ticks: note_start_ticks,
                                        kind: InternalEventKind::Midi {
                                            channel,
                                            message: MidiMessage::NoteOn {
                                                key: u7::from(base_note.min(127)),
                                                vel: u7::from(velocity),
                                            },
                                        },
                                    });
                                    (channel, base_note)
                                };

                                let forward_ties = note
                                    .ties
                                    .as_ref()
                                    .or_else(|| note.harmonic.as_ref().and_then(|h| h.sounding_note.ties.as_ref()));
                                let has_forward_tie = forward_ties.map_or(false, |t| !t.is_empty());

                                let mut has_forward_slur = false;
                                if let Some(slurs) = &event.slurs {
                                    for s in slurs {
                                        if let Some(n_id) = note_id_opt {
                                            if s.start_note.as_ref() == Some(n_id) {
                                                has_forward_slur = true;
                                                if let Some(end_id) = &s.end_note {
                                                    slur_target_note_ids.insert(end_id.clone());
                                                }
                                                slur_target_event_strings
                                                    .entry(s.target.clone())
                                                    .or_default()
                                                    .insert(string);
                                            }
                                        } else if s.start_note.is_none() {
                                            has_forward_slur = true;
                                            slur_target_event_strings
                                                .entry(s.target.clone())
                                                .or_default()
                                                .insert(string);
                                        }
                                    }
                                }

                                if has_forward_tie {
                                    let target = forward_ties.unwrap()[0].target.clone();
                                    if all_note_ids.contains(&target) {
                                        pending_ties.insert(target, (ch, note_val));
                                    } else {
                                        // Tie targeting nothing, rest, or non-note (Let Ring / L.R.):
                                        // Do not emit NoteOff now; ring until next note on this same string
                                        ringing_notes_by_string.insert(string, (ch, note_val));
                                    }
                                } else {
                                    // Legato overlap: if slur or slide, delay NoteOff by ~5% of a quarter note
                                    let overlap = if has_forward_slur || has_forward_slide {
                                        (self.ppq as f64 * 0.05) as u32
                                    } else {
                                        0
                                    };

                                    self.abs_events.push(InternalAbsoluteEvent {
                                        time_ticks: event_start_ticks
                                            + duration_ticks
                                            + overlap,
                                        kind: InternalEventKind::Midi {
                                            channel: ch,
                                            message: MidiMessage::NoteOff {
                                                key: u7::from(note_val.min(127)),
                                                vel: u7::from(64),
                                            },
                                        },
                                    });

                                    if !has_forward_slur && !has_forward_slide {
                                        self.abs_events.push(InternalAbsoluteEvent {
                                            time_ticks: event_start_ticks + duration_ticks,
                                            kind: InternalEventKind::Synth(
                                                crate::synth::SynthCommand::MuteString {
                                                    string_idx: string,
                                                    release_rate: 0.9965,
                                                },
                                            ),
                                        });
                                    }
                                }
                            }
                        }

                        // Emit percussion kit notes (no pitch bend or MPE)
                        if !event.kit_notes.is_empty() {
                            let perc_ch = if self.options.is_percussion {
                                self.options.percussion_channel
                            } else {
                                u4::from(part.percussion_midi_channel().saturating_sub(1).min(15))
                            };
                            let is_accented = event
                                .markings
                                .as_ref()
                                .map_or(false, |m| m.accent.is_some());

                            for kn in &event.kit_notes {
                                let comp = part
                                    .kit
                                    .as_ref()
                                    .and_then(|k| k.get(&kn.kit_component));
                                let midi_note = kn.ext.sound_override.unwrap_or_else(|| {
                                    comp.map(|c| c.resolve_midi_sound(kn.ext.symbol.as_deref()))
                                        .unwrap_or(38)
                                }).min(127);

                                let sym = kn.ext.symbol.as_deref();
                                let velocity = if sym == Some("g") {
                                    50
                                } else if is_accented {
                                    127
                                } else {
                                    100
                                };

                                // Flam: emit a soft grace hit right before the main hit
                                if sym == Some("f") {
                                    let grace_start = event_start_ticks.saturating_sub(25);
                                    let grace_end = (grace_start + 20).min(event_start_ticks);
                                    if grace_end > grace_start {
                                        self.abs_events.push(InternalAbsoluteEvent {
                                            time_ticks: grace_start,
                                            kind: InternalEventKind::Synth(
                                                crate::synth::SynthCommand::TriggerDrum {
                                                    gm_drum_note: midi_note,
                                                    velocity: (65.0_f32 / 127.0).clamp(0.05, 1.0),
                                                },
                                            ),
                                        });
                                        self.abs_events.push(InternalAbsoluteEvent {
                                            time_ticks: grace_start,
                                            kind: InternalEventKind::Midi {
                                                channel: perc_ch,
                                                message: MidiMessage::NoteOn {
                                                    key: u7::from(midi_note),
                                                    vel: u7::from(65),
                                                },
                                            },
                                        });
                                        self.abs_events.push(InternalAbsoluteEvent {
                                            time_ticks: grace_end,
                                            kind: InternalEventKind::Midi {
                                                channel: perc_ch,
                                                message: MidiMessage::NoteOff {
                                                    key: u7::from(midi_note),
                                                    vel: u7::from(64),
                                                },
                                            },
                                        });
                                    }
                                }

                                self.abs_events.push(InternalAbsoluteEvent {
                                    time_ticks: event_start_ticks,
                                    kind: InternalEventKind::Synth(
                                        crate::synth::SynthCommand::TriggerDrum {
                                            gm_drum_note: midi_note,
                                            velocity: (velocity as f32 / 127.0).clamp(0.05, 1.0),
                                        },
                                    ),
                                });
                                self.abs_events.push(InternalAbsoluteEvent {
                                    time_ticks: event_start_ticks,
                                    kind: InternalEventKind::Midi {
                                        channel: perc_ch,
                                        message: MidiMessage::NoteOn {
                                            key: u7::from(midi_note),
                                            vel: u7::from(velocity),
                                        },
                                    },
                                });
                                self.abs_events.push(InternalAbsoluteEvent {
                                    time_ticks: event_start_ticks + duration_ticks.max(20),
                                    kind: InternalEventKind::Midi {
                                        channel: perc_ch,
                                        message: MidiMessage::NoteOff {
                                            key: u7::from(midi_note),
                                            vel: u7::from(64),
                                        },
                                    },
                                });
                            }
                        }

                        if let Some(ev_id) = &event.id {
                            if let Some((ch, note_val)) = pending_ties.remove(ev_id) {
                                self.abs_events.push(InternalAbsoluteEvent {
                                    time_ticks: event_start_ticks + duration_ticks,
                                    kind: InternalEventKind::Midi {
                                        channel: ch,
                                        message: MidiMessage::NoteOff {
                                            key: u7::from(note_val.min(127)),
                                            vel: u7::from(64),
                                        },
                                    },
                                });
                            }
                        }
                    }
                }
            }
        }

        for (_, (ch, note_val)) in pending_ties.drain() {
            self.abs_events.push(InternalAbsoluteEvent {
                time_ticks: final_ticks,
                kind: InternalEventKind::Midi {
                    channel: ch,
                    message: MidiMessage::NoteOff {
                        key: u7::from(note_val.min(127)),
                        vel: u7::from(64),
                    },
                },
            });
        }

        for (_, (ch, note_val)) in ringing_notes_by_string.drain() {
            self.abs_events.push(InternalAbsoluteEvent {
                time_ticks: final_ticks,
                kind: InternalEventKind::DeferredNoteOff {
                    channel: ch,
                    key: u7::from(note_val.min(127)),
                },
            });
        }

        if final_ticks > 0 {
            self.abs_events.push(InternalAbsoluteEvent {
                time_ticks: final_ticks,
                kind: InternalEventKind::EndOfTrack,
            });
        }
    }

    fn resolve_deltas(mut self) -> Vec<PlaybackEvent> {
        self.abs_events.sort_by_key(|e| e.time_ticks);
        let mut playback_events = Vec::new();
        let mut last_time = 0;
        for abs_e in self.abs_events {
            let delta = abs_e.time_ticks.saturating_sub(last_time);
            last_time = abs_e.time_ticks;
            match abs_e.kind {
                InternalEventKind::Midi { channel, message } => {
                    playback_events.push(PlaybackEvent {
                        delta_ticks: delta,
                        kind: PlaybackEventKind::Midi { channel, message },
                    });
                }
                InternalEventKind::DeferredNoteOff { channel, key } => {
                    playback_events.push(PlaybackEvent {
                        delta_ticks: delta,
                        kind: PlaybackEventKind::DeferredNoteOff { channel, key },
                    });
                }
                InternalEventKind::Synth(cmd) => {
                    playback_events.push(PlaybackEvent {
                        delta_ticks: delta,
                        kind: PlaybackEventKind::Synth(cmd),
                    });
                }
                InternalEventKind::Tempo(mpb) => {
                    playback_events.push(PlaybackEvent {
                        delta_ticks: delta,
                        kind: PlaybackEventKind::Tempo(mpb),
                    });
                }
                InternalEventKind::EventMarker(idx) => {
                    playback_events.push(PlaybackEvent {
                        delta_ticks: delta,
                        kind: PlaybackEventKind::EventMarker(idx),
                    });
                }
                InternalEventKind::EndOfTrack => {
                    playback_events.push(PlaybackEvent {
                        delta_ticks: delta,
                        kind: PlaybackEventKind::EndOfTrack,
                    });
                }
            }
        }
        playback_events
    }

    pub fn generate(mut self) -> (Vec<PlaybackEvent>, f64) {
        let total_part_measures = self.doc.parts.first().map(|p| p.measures.len()).unwrap_or(0);
        let flattened_measures = compute_flattened_measures(&self.doc.global, total_part_measures);

        if let Some(part) = self.doc.parts.first() {
            if !part.is_percussion() && !self.options.is_percussion {
                let num_strings = part.num_strings() as u8;
                self.setup_channels_and_mpe(num_strings);
            }
            
            let mut raw_event_idx_map = Vec::new();
            let mut current_raw_idx = 0;
            for measure in &part.measures {
                let mut seq_map = Vec::new();
                for seq in &measure.sequences {
                    let mut ev_map = Vec::new();
                    let mut events_scaled = Vec::new();
                    walk_events_with_scaling(&seq.content, &mut events_scaled, 1.0);
                    for _ in events_scaled {
                        ev_map.push(current_raw_idx);
                        current_raw_idx += 1;
                    }
                    seq_map.push(ev_map);
                }
                raw_event_idx_map.push(seq_map);
            }

            let (measure_start_ticks, schedule_map) =
                self.compute_event_schedule(part, &flattened_measures);

            let start_event = self.options.start_event_idx.unwrap_or(0);
            let start_tick_offset = self.find_start_offset(
                part,
                start_event,
                &flattened_measures,
                &raw_event_idx_map,
                &schedule_map,
            );
            self.process_events(
                part,
                start_tick_offset,
                &flattened_measures,
                &raw_event_idx_map,
                &measure_start_ticks,
                &schedule_map,
            );
        }
        let ppq = self.ppq;
        (self.resolve_deltas(), ppq)
    }

    fn generate_for_part_with_offset(
        mut self,
        part_idx: usize,
        start_tick_offset: u32,
    ) -> Vec<InternalAbsoluteEvent> {
        let Some(part) = self.doc.parts.get(part_idx) else {
            return Vec::new();
        };
        let total_part_measures = part.measures.len();
        let flattened_measures = compute_flattened_measures(&self.doc.global, total_part_measures);

        if !part.is_percussion() && !self.options.is_percussion {
            let num_strings = part.num_strings() as u8;
            self.setup_channels_and_mpe(num_strings);
        }

        let mut raw_event_idx_map = Vec::new();
        let mut current_raw_idx = 0;
        for measure in &part.measures {
            let mut seq_map = Vec::new();
            for seq in &measure.sequences {
                let mut ev_map = Vec::new();
                let mut events_scaled = Vec::new();
                walk_events_with_scaling(&seq.content, &mut events_scaled, 1.0);
                for _ in events_scaled {
                    ev_map.push(current_raw_idx);
                    current_raw_idx += 1;
                }
                seq_map.push(ev_map);
            }
            raw_event_idx_map.push(seq_map);
        }

        let (measure_start_ticks, schedule_map) =
            self.compute_event_schedule(part, &flattened_measures);

        self.process_events(
            part,
            start_tick_offset,
            &flattened_measures,
            &raw_event_idx_map,
            &measure_start_ticks,
            &schedule_map,
        );
        self.abs_events
    }
}

/// Generates a unified multi-instrument playback track across all configured parts in `doc`.
pub fn generate_multi_part_playback_track(
    doc: &MnxDocument,
    part_configs: &[PartMidiConfig],
    default_bpm: f64,
    ppq: u15,
    start_part_idx: usize,
    start_event_idx: Option<usize>,
) -> (Vec<MultiPartPlaybackEvent>, f64) {
    let ppq_f64 = u16::from(ppq) as f64;
    if part_configs.is_empty() || doc.parts.is_empty() {
        return (Vec::new(), ppq_f64);
    }

    // 1. Compute start_tick_offset from start_part_idx and start_event_idx
    let start_tick_offset = if let (Some(start_ev), Some(start_part)) =
        (start_event_idx, doc.parts.get(start_part_idx))
    {
        let probe_gen = PlaybackTrackGenerator::new(
            doc,
            MidiOptions {
                default_bpm,
                ppq,
                ..Default::default()
            },
        );
        let flattened_measures =
            compute_flattened_measures(&doc.global, start_part.measures.len());
        let mut raw_event_idx_map = Vec::new();
        let mut current_raw_idx = 0;
        for measure in &start_part.measures {
            let mut seq_map = Vec::new();
            for seq in &measure.sequences {
                let mut ev_map = Vec::new();
                let mut events_scaled = Vec::new();
                walk_events_with_scaling(&seq.content, &mut events_scaled, 1.0);
                for _ in events_scaled {
                    ev_map.push(current_raw_idx);
                    current_raw_idx += 1;
                }
                seq_map.push(ev_map);
            }
            raw_event_idx_map.push(seq_map);
        }
        let (_measure_start_ticks, schedule_map) =
            probe_gen.compute_event_schedule(start_part, &flattened_measures);
        probe_gen.find_start_offset(
            start_part,
            start_ev,
            &flattened_measures,
            &raw_event_idx_map,
            &schedule_map,
        )
    } else {
        0
    };

    #[derive(Clone)]
    struct TaggedAbsEvent {
        time_ticks: u32,
        part_idx: usize,
        kind: MultiPartPlaybackEventKind,
    }

    let mut combined_abs: Vec<TaggedAbsEvent> = Vec::new();
    let mut max_end_tick = 0u32;

    for (cfg_i, cfg) in part_configs.iter().enumerate() {
        if cfg.part_idx >= doc.parts.len() {
            continue;
        }
        let opts = MidiOptions {
            pitch_bend_range: cfg.pitch_bend_range,
            string_to_channel: cfg.string_to_channel.clone(),
            default_bpm,
            ppq,
            start_event_idx: None,
            is_mpe: cfg.is_mpe,
            is_percussion: cfg.is_percussion,
            percussion_channel: cfg.percussion_channel,
        };
        let generator = PlaybackTrackGenerator::new(doc, opts);
        let part_abs = generator.generate_for_part_with_offset(cfg.part_idx, start_tick_offset);

        for ev in part_abs {
            match ev.kind {
                InternalEventKind::Tempo(mpb) => {
                    // Only emit global tempo events once (from the first configured part)
                    if cfg_i == 0 {
                        combined_abs.push(TaggedAbsEvent {
                            time_ticks: ev.time_ticks,
                            part_idx: cfg.part_idx,
                            kind: MultiPartPlaybackEventKind::Tempo(mpb),
                        });
                    }
                }
                InternalEventKind::Midi { channel, message } => {
                    if cfg.use_external_midi {
                        combined_abs.push(TaggedAbsEvent {
                            time_ticks: ev.time_ticks,
                            part_idx: cfg.part_idx,
                            kind: MultiPartPlaybackEventKind::Midi {
                                port_index: cfg.port_index,
                                channel,
                                message,
                            },
                        });
                    }
                }
                InternalEventKind::DeferredNoteOff { channel, key } => {
                    if cfg.use_external_midi {
                        combined_abs.push(TaggedAbsEvent {
                            time_ticks: ev.time_ticks,
                            part_idx: cfg.part_idx,
                            kind: MultiPartPlaybackEventKind::DeferredNoteOff {
                                port_index: cfg.port_index,
                                channel,
                                key,
                            },
                        });
                    }
                }
                InternalEventKind::Synth(cmd) => {
                    if cfg.use_internal_synth {
                        combined_abs.push(TaggedAbsEvent {
                            time_ticks: ev.time_ticks,
                            part_idx: cfg.part_idx,
                            kind: MultiPartPlaybackEventKind::Synth(cmd),
                        });
                    }
                }
                InternalEventKind::EventMarker(idx) => {
                    combined_abs.push(TaggedAbsEvent {
                        time_ticks: ev.time_ticks,
                        part_idx: cfg.part_idx,
                        kind: MultiPartPlaybackEventKind::PartEventMarker {
                            part_idx: cfg.part_idx,
                            event_idx: idx,
                        },
                    });
                }
                InternalEventKind::EndOfTrack => {
                    max_end_tick = max_end_tick.max(ev.time_ticks);
                }
            }
        }
    }

    if max_end_tick > 0 {
        combined_abs.push(TaggedAbsEvent {
            time_ticks: max_end_tick,
            part_idx: 0,
            kind: MultiPartPlaybackEventKind::EndOfTrack,
        });
    }

    combined_abs.sort_by_key(|e| e.time_ticks);

    let mut playback_events = Vec::with_capacity(combined_abs.len());
    let mut last_time = 0u32;
    let mut current_synth_part: Option<usize> = None;
    for abs_e in combined_abs {
        let mut delta = abs_e.time_ticks.saturating_sub(last_time);
        last_time = abs_e.time_ticks;
        if matches!(abs_e.kind, MultiPartPlaybackEventKind::Synth(_)) {
            if current_synth_part != Some(abs_e.part_idx) {
                current_synth_part = Some(abs_e.part_idx);
                playback_events.push(MultiPartPlaybackEvent {
                    delta_ticks: delta,
                    kind: MultiPartPlaybackEventKind::Synth(
                        crate::synth::SynthCommand::SetActivePart(abs_e.part_idx as u8),
                    ),
                });
                delta = 0;
            }
        }
        playback_events.push(MultiPartPlaybackEvent {
            delta_ticks: delta,
            kind: abs_e.kind,
        });
    }

    (playback_events, ppq_f64)
}

/// Converts a delta-tick `MultiPartPlaybackEvent` stream into a wall-clock microsecond schedule
/// aligned across Internal Synth (`0 ms`) and each active MIDI output port's signed latency offset.
///
/// Sign convention in `port_offsets_ms`:
/// - Positive `+N ms` means external MIDI on that port sounds `N ms` late relative to Internal Synth,
///   so MIDI events fire earlier (Internal Synth events are shifted later by `N ms`).
/// - Negative `-N ms` means external MIDI sounds `N ms` early relative to Internal Synth,
///   so MIDI events on that port are shifted later by `N ms`.
///
/// The earliest active stream always starts at `0 us` (zero unnecessary startup delay), and
/// relative event order within every stream (e.g. `SetActivePart` -> `TriggerString` or
/// `PitchBend` -> `NoteOn`) is strictly preserved.
pub fn build_latency_aligned_schedule(
    track: Vec<MultiPartPlaybackEvent>,
    ppq: f64,
    port_offsets_ms: &HashMap<usize, i32>,
) -> Vec<TimedMultiPartEvent> {
    let mut tempo_micros_per_beat = 500_000.0_f64;
    let mut cur_time_us_f64 = 0.0_f64;
    let mut raw: Vec<(u64, usize, MultiPartPlaybackEventKind)> = Vec::with_capacity(track.len());
    let mut has_synth = false;
    let mut active_midi_ports: std::collections::HashSet<usize> = std::collections::HashSet::new();

    for (seq_idx, ev) in track.into_iter().enumerate() {
        if ev.delta_ticks > 0 {
            cur_time_us_f64 += (ev.delta_ticks as f64) * (tempo_micros_per_beat / ppq);
        }
        match ev.kind {
            MultiPartPlaybackEventKind::Tempo(t) => {
                tempo_micros_per_beat = t as f64;
            }
            other => {
                match &other {
                    MultiPartPlaybackEventKind::Synth(_) => {
                        has_synth = true;
                    }
                    MultiPartPlaybackEventKind::Midi { port_index, .. }
                    | MultiPartPlaybackEventKind::DeferredNoteOff { port_index, .. } => {
                        active_midi_ports.insert(*port_index);
                    }
                    _ => {}
                }
                raw.push((cur_time_us_f64.round().max(0.0) as u64, seq_idx, other));
            }
        }
    }

    let mut active_latencies_us: Vec<i64> = Vec::new();
    if has_synth {
        active_latencies_us.push(0);
    }
    for port in &active_midi_ports {
        let offset_ms = port_offsets_ms
            .get(port)
            .copied()
            .unwrap_or(0)
            .clamp(MIN_MIDI_SYNC_OFFSET_MS, MAX_MIDI_SYNC_OFFSET_MS);
        active_latencies_us.push((offset_ms as i64) * 1000);
    }

    let max_latency_us = active_latencies_us.iter().copied().max().unwrap_or(0);
    let min_latency_us = active_latencies_us.iter().copied().min().unwrap_or(0);

    // Audible playhead alignment: matches Internal Synth dispatch time when synth is active,
    // or 0 when only a single MIDI port is active (max == min).
    let marker_shift_us: u64 = if has_synth {
        (max_latency_us - 0).max(0) as u64
    } else {
        0
    };
    let end_shift_us: u64 = (max_latency_us - min_latency_us).max(0) as u64;

    let mut shifted: Vec<(u64, usize, MultiPartPlaybackEventKind)> = Vec::with_capacity(raw.len());
    for (base_us, seq_idx, kind) in raw {
        let shift_us: u64 = match &kind {
            MultiPartPlaybackEventKind::Midi { port_index, .. }
            | MultiPartPlaybackEventKind::DeferredNoteOff { port_index, .. } => {
                let lat_us = (port_offsets_ms
                    .get(port_index)
                    .copied()
                    .unwrap_or(0)
                    .clamp(MIN_MIDI_SYNC_OFFSET_MS, MAX_MIDI_SYNC_OFFSET_MS)
                    as i64)
                    * 1000;
                (max_latency_us - lat_us).max(0) as u64
            }
            MultiPartPlaybackEventKind::Synth(_) => (max_latency_us - 0).max(0) as u64,
            MultiPartPlaybackEventKind::PartEventMarker { .. } => marker_shift_us,
            MultiPartPlaybackEventKind::EndOfTrack => end_shift_us,
            MultiPartPlaybackEventKind::Tempo(_) => 0,
        };
        shifted.push((base_us.saturating_add(shift_us), seq_idx, kind));
    }

    shifted.sort_by_key(|(time_us, seq_idx, _)| (*time_us, *seq_idx));
    shifted
        .into_iter()
        .map(|(time_us, _, kind)| TimedMultiPartEvent { time_us, kind })
        .collect()
}

/// Computes the flattened playback order of measures respecting repeats (repeatStart, repeatEnd)
/// and alternate endings (voltas).
pub fn compute_flattened_measures(
    global: &crate::mnx::Global,
    num_part_measures: usize,
) -> Vec<usize> {
    let mut flattened_measures = Vec::new();
    let num_measures = if global.measures.is_empty() {
        num_part_measures
    } else {
        global.measures.len().min(num_part_measures)
    };

    if num_measures == 0 {
        return flattened_measures;
    }

    if global.measures.is_empty() {
        for i in 0..num_measures {
            flattened_measures.push(i);
        }
        return flattened_measures;
    }

    struct EndingRange {
        start_m: usize,
        duration: usize,
        numbers: Vec<u32>,
    }

    let mut endings: Vec<EndingRange> = Vec::new();
    for (idx, gm) in global.measures.iter().enumerate().take(num_measures) {
        if let Some(ending) = &gm.ending {
            endings.push(EndingRange {
                start_m: idx,
                duration: ending.duration.max(1) as usize,
                numbers: ending.numbers.clone(),
            });
        }
    }

    let mut m = 0;
    let mut active_repeat_start = 0;
    let mut pass_count: u32 = 1;
    let mut steps_count = 0;
    const MAX_STEPS: usize = 10_000;

    while m < num_measures && steps_count < MAX_STEPS {
        steps_count += 1;
        let gm = &global.measures[m];

        // If this measure starts a repeat block
        if gm.repeat_start.is_some() && pass_count == 1 {
            active_repeat_start = m;
        }

        // Determine the next repeat_start boundary after active_repeat_start
        let next_repeat_start = (active_repeat_start + 1..num_measures)
            .find(|&i| global.measures[i].repeat_start.is_some())
            .unwrap_or(num_measures);

        // Collect all endings belonging to this repeat section
        let section_endings: Vec<&EndingRange> = endings
            .iter()
            .filter(|e| e.start_m >= active_repeat_start && e.start_m < next_repeat_start)
            .collect();

        // End of the last ending in this section (if any)
        let section_endings_end = section_endings
            .iter()
            .map(|e| e.start_m + e.duration)
            .max();

        // If we have advanced past all endings of this section, reset pass_count and active_repeat_start
        if let Some(end_m) = section_endings_end {
            if m >= end_m && pass_count > 1 {
                pass_count = 1;
                active_repeat_start = m;
            }
        }

        // Compute max_pass for this repeat section
        let max_pass: u32 = if !section_endings.is_empty() {
            section_endings
                .iter()
                .flat_map(|e| e.numbers.iter())
                .copied()
                .max()
                .unwrap_or(2)
        } else {
            // Check if there is a repeat_end in this section
            (active_repeat_start..next_repeat_start)
                .filter_map(|i| global.measures[i].repeat_end.as_ref())
                .map(|re| re.times.max(1))
                .next()
                .unwrap_or(2)
        };

        // Check if measure m is the start of an ending
        if let Some(cur_ending) = section_endings.iter().find(|e| e.start_m == m) {
            if !cur_ending.numbers.contains(&pass_count) {
                // Skip this ending! Find an ending in this section that matches pass_count
                if let Some(next_matching_ending) = section_endings
                    .iter()
                    .find(|e| e.start_m > m && e.numbers.contains(&pass_count))
                {
                    m = next_matching_ending.start_m;
                    continue;
                } else {
                    // No matching ending found for this pass; jump past all endings in this section
                    let last_ending_end = section_endings_end.unwrap_or(m + cur_ending.duration);
                    m = last_ending_end;
                    continue;
                }
            }
        }

        // Play this measure
        flattened_measures.push(m);

        // Check if this measure triggers a repeat
        let is_repeat_end = gm.repeat_end.is_some()
            || (pass_count < max_pass
                && section_endings.iter().any(|e| {
                    e.start_m + e.duration - 1 == m && e.numbers.contains(&pass_count)
                })
                && section_endings.iter().any(|e| e.start_m == m + 1));

        if is_repeat_end {
            if pass_count < max_pass {
                pass_count += 1;
                m = active_repeat_start;
                continue;
            } else {
                // Finished all passes for this repeat block
                pass_count = 1;
                active_repeat_start = m + 1;
                m += 1;
                continue;
            }
        }

        m += 1;
    }

    flattened_measures
}

pub fn generate_playback_track(
    doc: &MnxDocument,
    options: MidiOptions,
) -> (Vec<PlaybackEvent>, f64) {
    PlaybackTrackGenerator::new(doc, options).generate()
}

pub fn generate_midi<'a>(doc: &MnxDocument, options: MidiOptions) -> Smf<'a> {
    let ppq = options.ppq;
    let (playback_events, _) = generate_playback_track(doc, options);

    let header = Header::new(Format::SingleTrack, Timing::Metrical(ppq));
    let mut smf = Smf::new(header);
    let mut track = Vec::new();

    let mut accumulated_delta = 0;
    for ev in playback_events {
        accumulated_delta += ev.delta_ticks;
        match ev.kind {
            PlaybackEventKind::Tempo(t) => {
                track.push(TrackEvent {
                    delta: u28::from_int_lossy(accumulated_delta),
                    kind: TrackEventKind::Meta(MetaMessage::Tempo(u24::from_int_lossy(t))),
                });
                accumulated_delta = 0;
            }
            PlaybackEventKind::Midi { channel, message } => {
                track.push(TrackEvent {
                    delta: u28::from_int_lossy(accumulated_delta),
                    kind: TrackEventKind::Midi { channel, message },
                });
                accumulated_delta = 0;
            }
            PlaybackEventKind::DeferredNoteOff { channel, key } => {
                track.push(TrackEvent {
                    delta: u28::from_int_lossy(accumulated_delta),
                    kind: TrackEventKind::Midi {
                        channel,
                        message: MidiMessage::NoteOff {
                            key,
                            vel: u7::from(64),
                        },
                    },
                });
                accumulated_delta = 0;
            }
            PlaybackEventKind::EventMarker(_)
            | PlaybackEventKind::Synth(_)
            | PlaybackEventKind::EndOfTrack => {
                // Internal to player sequencer; omit from standard SMF (accumulated_delta is carried into EndOfTrack below)
            }
        }
    }

    // End of Track
    track.push(TrackEvent {
        delta: u28::from_int_lossy(accumulated_delta),
        kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
    });

    smf.tracks.push(track);
    smf
}

/// Helper to serialize a midly MidiMessage into standard MIDI byte arrays for midir
pub fn serialize_midi_message(channel: u4, message: &MidiMessage) -> Vec<u8> {
    let status_nibble = match message {
        MidiMessage::NoteOff { .. } => 0x80,
        MidiMessage::NoteOn { .. } => 0x90,
        MidiMessage::Aftertouch { .. } => 0xA0,
        MidiMessage::Controller { .. } => 0xB0,
        MidiMessage::ProgramChange { .. } => 0xC0,
        MidiMessage::ChannelAftertouch { .. } => 0xD0,
        MidiMessage::PitchBend { .. } => 0xE0,
    };
    let status_byte = status_nibble | channel.as_int();

    match message {
        MidiMessage::NoteOn { key, vel } | MidiMessage::NoteOff { key, vel } => {
            vec![status_byte, key.as_int(), vel.as_int()]
        }
        MidiMessage::Controller { controller, value } => {
            vec![status_byte, controller.as_int(), value.as_int()]
        }
        MidiMessage::ProgramChange { program } => {
            vec![status_byte, program.as_int()]
        }
        MidiMessage::PitchBend { bend } => {
            let val = bend.0.as_int();
            let lsb = (val & 0x7F) as u8;
            let msb = ((val >> 7) & 0x7F) as u8;
            vec![status_byte, lsb, msb]
        }
        MidiMessage::Aftertouch { key, vel } => {
            vec![status_byte, key.as_int(), vel.as_int()]
        }
        MidiMessage::ChannelAftertouch { vel } => {
            vec![status_byte, vel.as_int()]
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MidiPortInfo {
    pub id: usize,
    pub name: String,
}

pub fn get_midi_output_ports() -> Vec<MidiPortInfo> {
    match midir::MidiOutput::new("guitab_probe") {
        Ok(out) => {
            let mut ports = Vec::new();
            for (idx, p) in out.ports().iter().enumerate() {
                let name = out.port_name(p).unwrap_or_else(|_| format!("Port {}", idx));
                ports.push(MidiPortInfo { id: idx, name });
            }
            ports
        }
        Err(_) => Vec::new(),
    }
}

#[derive(Debug, Clone)]
pub struct NotePreview {
    pub channel: midly::num::u4,
    pub key: midly::num::u7,
    pub pitch_bend: Option<u16>,
    pub velocity: midly::num::u7,
}

pub struct CachedMidiConnection {
    pub port_index: usize,
    pub conn: midir::MidiOutputConnection,
}

pub fn ensure_cached_connection(
    connections: &std::sync::Mutex<Vec<CachedMidiConnection>>,
    port_index: usize,
) -> Result<(), String> {
    if cfg!(test) {
        return Ok(());
    }
    let mut guard = connections
        .lock()
        .map_err(|_| String::from("MIDI connection lock poisoned"))?;
    if guard.iter().any(|c| c.port_index == port_index) {
        return Ok(());
    }
    let midi_out = midir::MidiOutput::new("guitab_player")
        .map_err(|e| format!("Failed to create MidiOutput: {}", e))?;
    let ports = midi_out.ports();
    let port = ports
        .get(port_index)
        .ok_or_else(|| format!("Selected MIDI port index {} not found", port_index))?;
    let conn = midi_out
        .connect(port, "mnx_output")
        .map_err(|e| format!("Failed to connect to MIDI port: {}", e))?;
    guard.push(CachedMidiConnection { port_index, conn });
    Ok(())
}

/// Duration (in ms) to let external MIDI notes/tails finish ringing out after natural end-of-piece
/// before sending deferred NoteOffs and gentle controller resets.
const END_OF_PIECE_MIDI_TAIL_MS: u64 = 2500;

fn track_midi_note_state(
    active_notes: &std::sync::Arc<std::sync::Mutex<Vec<(usize, u8, u8)>>>,
    port_index: usize,
    channel: u4,
    message: &MidiMessage,
) {
    let ch = channel.as_int();
    match message {
        MidiMessage::NoteOn { key, vel } if vel.as_int() > 0 => {
            if let Ok(mut guard) = active_notes.lock() {
                let entry = (port_index, ch, key.as_int());
                if !guard.contains(&entry) {
                    guard.push(entry);
                }
            }
        }
        MidiMessage::NoteOff { key, .. } | MidiMessage::NoteOn { key, .. } => {
            if let Ok(mut guard) = active_notes.lock() {
                guard.retain(|&(p, c, k)| !(p == port_index && c == ch && k == key.as_int()));
            }
        }
        _ => {}
    }
}

fn send_midi_note_offs_for_active(
    connections: &std::sync::Arc<std::sync::Mutex<Vec<CachedMidiConnection>>>,
    active_notes: &std::sync::Arc<std::sync::Mutex<Vec<(usize, u8, u8)>>>,
) {
    let pending: Vec<(usize, u8, u8)> = active_notes
        .lock()
        .map(|mut g| std::mem::take(&mut *g))
        .unwrap_or_default();
    if pending.is_empty() {
        return;
    }
    if let Ok(mut guard) = connections.lock() {
        for (port_index, ch, key) in pending {
            if let Some(cached) = guard.iter_mut().find(|c| c.port_index == port_index) {
                let _ = cached.conn.send(&[0x80 | (ch & 0x0F), key & 0x7F, 64]);
            }
        }
    }
}

fn send_midi_gentle_release_to_ports(
    connections: &std::sync::Arc<std::sync::Mutex<Vec<CachedMidiConnection>>>,
    active_notes: &std::sync::Arc<std::sync::Mutex<Vec<(usize, u8, u8)>>>,
    ports: &[usize],
) {
    send_midi_note_offs_for_active(connections, active_notes);
    if let Ok(mut guard) = connections.lock() {
        for &p_idx in ports {
            if let Some(cached) = guard.iter_mut().find(|c| c.port_index == p_idx) {
                for ch in 0..16 {
                    let status_cc = 0xB0 | ch;
                    let _ = cached.conn.send(&[status_cc, 123, 0]); // All Notes Off (natural release)
                    let _ = cached.conn.send(&[status_cc, 121, 0]); // Reset All Controllers
                }
            }
        }
    }
}

fn send_midi_hard_stop_to_ports(
    connections: &std::sync::Arc<std::sync::Mutex<Vec<CachedMidiConnection>>>,
    active_notes: &std::sync::Arc<std::sync::Mutex<Vec<(usize, u8, u8)>>>,
    ports: &[usize],
) {
    send_midi_note_offs_for_active(connections, active_notes);
    if let Ok(mut guard) = connections.lock() {
        for &p_idx in ports {
            if let Some(cached) = guard.iter_mut().find(|c| c.port_index == p_idx) {
                for ch in 0..16 {
                    let status_cc = 0xB0 | ch;
                    let _ = cached.conn.send(&[status_cc, 123, 0]); // All Notes Off
                    let _ = cached.conn.send(&[status_cc, 120, 0]); // All Sound Off (hard cut)
                    let _ = cached.conn.send(&[status_cc, 121, 0]); // Reset All Controllers
                }
            }
        }
    }
}

pub struct MidiPlayer {
    stop_signal: std::sync::Arc<std::sync::atomic::AtomicBool>,
    in_tail_release: std::sync::Arc<std::sync::atomic::AtomicBool>,
    current_event: std::sync::Arc<std::sync::atomic::AtomicI64>,
    current_part_events: std::sync::Arc<std::sync::Mutex<Vec<Option<usize>>>>,
    connections: std::sync::Arc<std::sync::Mutex<Vec<CachedMidiConnection>>>,
    active_midi_notes: std::sync::Arc<std::sync::Mutex<Vec<(usize, u8, u8)>>>,
    last_used_ports: Vec<usize>,
    handle: Option<std::thread::JoinHandle<()>>,
    is_preview: bool,
    is_sync_test: bool,
    synth_sender: Option<crate::synth::SynthSender>,
    use_external_midi: bool,
}

impl Drop for MidiPlayer {
    fn drop(&mut self) {
        self.stop();
    }
}

impl MidiPlayer {
    pub fn new() -> Self {
        Self {
            stop_signal: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            in_tail_release: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            current_event: std::sync::Arc::new(std::sync::atomic::AtomicI64::new(-1)),
            current_part_events: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            connections: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            active_midi_notes: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            last_used_ports: Vec::new(),
            handle: None,
            is_preview: false,
            is_sync_test: false,
            synth_sender: None,
            use_external_midi: true,
        }
    }

    /// Configures whether playback routes events to the internal synthesizer, external MIDI, or both.
    pub fn set_synth_routing(
        &mut self,
        synth_sender: Option<crate::synth::SynthSender>,
        use_external_midi: bool,
    ) {
        self.synth_sender = synth_sender;
        self.use_external_midi = use_external_midi;
    }

    pub fn connections_arc(&self) -> std::sync::Arc<std::sync::Mutex<Vec<CachedMidiConnection>>> {
        std::sync::Arc::clone(&self.connections)
    }

    fn ensure_connection(&self, port_index: usize) -> Result<(), String> {
        ensure_cached_connection(&self.connections, port_index)
    }

    pub fn is_playing(&self) -> bool {
        if self.is_preview || self.is_sync_test {
            return false;
        }
        if let Some(h) = &self.handle {
            if h.is_finished() {
                false
            } else {
                !self.stop_signal.load(std::sync::atomic::Ordering::Relaxed)
                    && !self
                        .in_tail_release
                        .load(std::sync::atomic::Ordering::Relaxed)
            }
        } else {
            false
        }
    }

    /// Returns `true` while the live Sync Test calibration pulse is running.
    pub fn is_sync_testing(&self) -> bool {
        if !self.is_sync_test {
            return false;
        }
        if let Some(h) = &self.handle {
            !h.is_finished() && !self.stop_signal.load(std::sync::atomic::Ordering::Relaxed)
        } else {
            false
        }
    }

    /// Returns `true` while the piece has naturally ended and external MIDI is in its ring-out tail.
    pub fn is_in_tail_release(&self) -> bool {
        if self.is_preview || self.is_sync_test {
            return false;
        }
        if let Some(h) = &self.handle {
            !h.is_finished()
                && !self.stop_signal.load(std::sync::atomic::Ordering::Relaxed)
                && self
                    .in_tail_release
                    .load(std::sync::atomic::Ordering::Relaxed)
        } else {
            false
        }
    }

    pub fn current_event_idx(&self) -> Option<usize> {
        if !self.is_playing() {
            return None;
        }
        let val = self
            .current_event
            .load(std::sync::atomic::Ordering::Relaxed);
        if val >= 0 { Some(val as usize) } else { None }
    }

    pub fn current_event_idx_for_part(&self, part_idx: usize) -> Option<usize> {
        if !self.is_playing() {
            return None;
        }
        if let Ok(guard) = self.current_part_events.lock() {
            if guard.iter().any(|v| v.is_some()) {
                return guard.get(part_idx).copied().flatten();
            }
        }
        if part_idx == 0 {
            self.current_event_idx()
        } else {
            None
        }
    }

    fn stop_internal(&mut self, silence_internal_synth: bool) {
        self.is_preview = false;
        self.is_sync_test = false;
        self.stop_signal
            .store(true, std::sync::atomic::Ordering::SeqCst);
        self.in_tail_release
            .store(false, std::sync::atomic::Ordering::SeqCst);
        self.current_event
            .store(-1, std::sync::atomic::Ordering::SeqCst);
        if let Ok(mut guard) = self.current_part_events.lock() {
            guard.clear();
        }
        if let Some(h) = self.handle.take() {
            h.thread().unpark();
            let _ = h.join();
        }
        if silence_internal_synth {
            if let Some(sender) = &self.synth_sender {
                sender.all_notes_off();
            }
            if !self.last_used_ports.is_empty() {
                send_midi_hard_stop_to_ports(
                    &self.connections,
                    &self.active_midi_notes,
                    &self.last_used_ports,
                );
            }
        } else {
            send_midi_note_offs_for_active(&self.connections, &self.active_midi_notes);
        }
    }

    pub fn stop(&mut self) {
        self.stop_internal(true);
    }

    pub fn play(
        &mut self,
        doc: &MnxDocument,
        options: MidiOptions,
        port_index: usize,
    ) -> Result<(), String> {
        self.stop();
        let use_midi = self.use_external_midi;
        if use_midi {
            self.ensure_connection(port_index)?;
            self.last_used_ports = vec![port_index];
        } else {
            self.last_used_ports.clear();
        }

        let (track, ppq) = generate_playback_track(doc, options);

        let stop_flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.stop_signal = stop_flag.clone();

        let tail_flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.in_tail_release = tail_flag.clone();

        let current_event_tracker = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(-1));
        self.current_event = current_event_tracker.clone();

        let part_events_tracker = std::sync::Arc::new(std::sync::Mutex::new(vec![None; doc.parts.len().max(1)]));
        self.current_part_events = part_events_tracker.clone();

        let active_notes_arc = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        self.active_midi_notes = active_notes_arc.clone();

        let conn_arc = self.connections.clone();
        let synth_tx = self.synth_sender.clone();

        let handle = std::thread::spawn(move || {
            let mut tempo_micros_per_beat = 500_000.0_f64;
            let mut next_deadline = std::time::Instant::now();

            for event in track {
                if stop_flag.load(std::sync::atomic::Ordering::SeqCst) {
                    break;
                }

                let delta_ticks = event.delta_ticks as f64;
                if delta_ticks > 0.0 {
                    let micros = delta_ticks * (tempo_micros_per_beat / ppq);
                    next_deadline += std::time::Duration::from_micros(micros.round() as u64);

                    loop {
                        if stop_flag.load(std::sync::atomic::Ordering::SeqCst) {
                            break;
                        }
                        let now = std::time::Instant::now();
                        if now >= next_deadline {
                            break;
                        }
                        std::thread::park_timeout(next_deadline - now);
                    }

                    if stop_flag.load(std::sync::atomic::Ordering::SeqCst) {
                        break;
                    }
                }

                match event.kind {
                    PlaybackEventKind::Tempo(t) => {
                        tempo_micros_per_beat = t as f64;
                    }
                    PlaybackEventKind::Midi { channel, message } => {
                        if use_midi {
                            let bytes = serialize_midi_message(channel, &message);
                            if !bytes.is_empty() {
                                if let Ok(mut guard) = conn_arc.lock() {
                                    if let Some(cached) = guard.iter_mut().find(|c| c.port_index == port_index) {
                                        let _ = cached.conn.send(&bytes);
                                    }
                                }
                            }
                            track_midi_note_state(&active_notes_arc, port_index, channel, &message);
                        }
                    }
                    PlaybackEventKind::DeferredNoteOff { .. } => {
                        // Let Ring notes stay open in active_notes_arc until the natural ring-out tail finishes.
                    }
                    PlaybackEventKind::Synth(cmd) => {
                        if let Some(tx) = &synth_tx {
                            tx.send(cmd);
                        }
                    }
                    PlaybackEventKind::EventMarker(idx) => {
                        current_event_tracker
                            .store(idx as i64, std::sync::atomic::Ordering::Relaxed);
                        if let Ok(mut guard) = part_events_tracker.lock() {
                            if let Some(slot) = guard.get_mut(0) {
                                *slot = Some(idx);
                            }
                        }
                    }
                    PlaybackEventKind::EndOfTrack => {}
                }
            }

            let was_stopped = stop_flag.load(std::sync::atomic::Ordering::SeqCst);
            current_event_tracker.store(-1, std::sync::atomic::Ordering::Relaxed);
            if let Ok(mut guard) = part_events_tracker.lock() {
                guard.clear();
            }

            if was_stopped {
                // Hard stop requested by user: cut internal synth and external MIDI immediately.
                if let Some(tx) = &synth_tx {
                    tx.all_notes_off();
                }
                if use_midi {
                    send_midi_hard_stop_to_ports(&conn_arc, &active_notes_arc, &[port_index]);
                }
            } else if use_midi {
                // Natural end of piece: allow internal synth to decay naturally without AllNotesOff,
                // and let external MIDI ringing notes / release tails finish before sending releases.
                tail_flag.store(true, std::sync::atomic::Ordering::SeqCst);
                let tail_deadline = std::time::Instant::now()
                    + std::time::Duration::from_millis(END_OF_PIECE_MIDI_TAIL_MS);
                loop {
                    if stop_flag.load(std::sync::atomic::Ordering::SeqCst) {
                        break;
                    }
                    let now = std::time::Instant::now();
                    if now >= tail_deadline {
                        break;
                    }
                    std::thread::park_timeout(tail_deadline - now);
                }
                if !stop_flag.load(std::sync::atomic::Ordering::SeqCst) {
                    send_midi_gentle_release_to_ports(&conn_arc, &active_notes_arc, &[port_index]);
                }
                tail_flag.store(false, std::sync::atomic::Ordering::SeqCst);
            }
        });

        self.handle = Some(handle);
        Ok(())
    }

    pub fn play_multi_part(
        &mut self,
        doc: &MnxDocument,
        part_configs: Vec<PartMidiConfig>,
        default_bpm: f64,
        ppq: u15,
        active_part_idx: usize,
        start_event_idx: Option<usize>,
    ) -> Result<(), String> {
        self.stop();

        let midi_allowed = self.use_external_midi;
        let mut port_offsets_ms: HashMap<usize, i32> = HashMap::new();
        let mut used_ports: Vec<usize> = Vec::new();
        if midi_allowed {
            for cfg in &part_configs {
                if cfg.use_external_midi {
                    self.ensure_connection(cfg.port_index)?;
                    used_ports.push(cfg.port_index);
                    port_offsets_ms.insert(cfg.port_index, cfg.midi_sync_offset_ms);
                }
            }
            used_ports.sort_unstable();
            used_ports.dedup();
        }
        let use_midi = midi_allowed && !used_ports.is_empty();
        self.last_used_ports = used_ports.clone();

        let (track, ppq_f64) = generate_multi_part_playback_track(
            doc,
            &part_configs,
            default_bpm,
            ppq,
            active_part_idx,
            start_event_idx,
        );
        let schedule = build_latency_aligned_schedule(track, ppq_f64, &port_offsets_ms);

        let stop_flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.stop_signal = stop_flag.clone();

        let tail_flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.in_tail_release = tail_flag.clone();

        let current_event_tracker = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(-1));
        self.current_event = current_event_tracker.clone();

        let part_events_tracker = std::sync::Arc::new(std::sync::Mutex::new(vec![None; doc.parts.len().max(1)]));
        self.current_part_events = part_events_tracker.clone();

        let active_notes_arc = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        self.active_midi_notes = active_notes_arc.clone();

        let conn_arc = self.connections.clone();
        let synth_tx = self.synth_sender.clone();
        used_ports.shrink_to_fit();

        let handle = std::thread::spawn(move || {
            let playback_start = std::time::Instant::now();

            for event in schedule {
                if stop_flag.load(std::sync::atomic::Ordering::SeqCst) {
                    break;
                }

                if event.time_us > 0 {
                    let deadline =
                        playback_start + std::time::Duration::from_micros(event.time_us);
                    loop {
                        if stop_flag.load(std::sync::atomic::Ordering::SeqCst) {
                            break;
                        }
                        let now = std::time::Instant::now();
                        if now >= deadline {
                            break;
                        }
                        std::thread::park_timeout(deadline - now);
                    }

                    if stop_flag.load(std::sync::atomic::Ordering::SeqCst) {
                        break;
                    }
                }

                match event.kind {
                    MultiPartPlaybackEventKind::Tempo(_) => {}
                    MultiPartPlaybackEventKind::Midi {
                        port_index,
                        channel,
                        message,
                    } => {
                        if use_midi {
                            let bytes = serialize_midi_message(channel, &message);
                            if !bytes.is_empty() {
                                if let Ok(mut guard) = conn_arc.lock() {
                                    if let Some(cached) =
                                        guard.iter_mut().find(|c| c.port_index == port_index)
                                    {
                                        let _ = cached.conn.send(&bytes);
                                    }
                                }
                            }
                            track_midi_note_state(&active_notes_arc, port_index, channel, &message);
                        }
                    }
                    MultiPartPlaybackEventKind::DeferredNoteOff { .. } => {
                        // Let Ring notes stay open in active_notes_arc until the natural ring-out tail finishes.
                    }
                    MultiPartPlaybackEventKind::Synth(cmd) => {
                        if let Some(tx) = &synth_tx {
                            tx.send(cmd);
                        }
                    }
                    MultiPartPlaybackEventKind::PartEventMarker {
                        part_idx,
                        event_idx,
                    } => {
                        if part_idx == active_part_idx {
                            current_event_tracker
                                .store(event_idx as i64, std::sync::atomic::Ordering::Relaxed);
                        }
                        if let Ok(mut guard) = part_events_tracker.lock() {
                            if let Some(slot) = guard.get_mut(part_idx) {
                                *slot = Some(event_idx);
                            }
                        }
                    }
                    MultiPartPlaybackEventKind::EndOfTrack => {}
                }
            }

            let was_stopped = stop_flag.load(std::sync::atomic::Ordering::SeqCst);
            current_event_tracker.store(-1, std::sync::atomic::Ordering::Relaxed);
            if let Ok(mut guard) = part_events_tracker.lock() {
                guard.clear();
            }

            if was_stopped {
                // Hard stop requested by user: cut internal synth and external MIDI immediately.
                if let Some(tx) = &synth_tx {
                    tx.all_notes_off();
                }
                if use_midi {
                    send_midi_hard_stop_to_ports(&conn_arc, &active_notes_arc, &used_ports);
                }
            } else if use_midi {
                // Natural end of piece: allow internal synth to decay naturally without AllNotesOff,
                // and let external MIDI ringing notes / release tails finish before sending releases.
                tail_flag.store(true, std::sync::atomic::Ordering::SeqCst);
                let tail_deadline = std::time::Instant::now()
                    + std::time::Duration::from_millis(END_OF_PIECE_MIDI_TAIL_MS);
                loop {
                    if stop_flag.load(std::sync::atomic::Ordering::SeqCst) {
                        break;
                    }
                    let now = std::time::Instant::now();
                    if now >= tail_deadline {
                        break;
                    }
                    std::thread::park_timeout(tail_deadline - now);
                }
                if !stop_flag.load(std::sync::atomic::Ordering::SeqCst) {
                    send_midi_gentle_release_to_ports(&conn_arc, &active_notes_arc, &used_ports);
                }
                tail_flag.store(false, std::sync::atomic::Ordering::SeqCst);
            }
        });

        self.handle = Some(handle);
        Ok(())
    }

    pub fn play_preview(
        &mut self,
        notes: Vec<NotePreview>,
        port_index: usize,
        duration_ms: u64,
        is_mpe: bool,
        member_channels: u8,
        pb_range: u8,
    ) -> Result<(), String> {
        self.play_preview_with_sync(
            notes,
            port_index,
            duration_ms,
            is_mpe,
            member_channels,
            pb_range,
            0,
            Vec::new(),
        )
    }

    /// Plays a short external MIDI preview with optional latency sync compensation against
    /// `delayed_synth_cmds`:
    /// - `sync_offset_ms > 0`: fires external MIDI immediately and delays `delayed_synth_cmds`
    ///   by `sync_offset_ms` ms so both streams sound together.
    /// - `sync_offset_ms < 0`: caller already triggered internal synth immediately; delays
    ///   external MIDI NoteOn by `-sync_offset_ms` ms.
    /// - `sync_offset_ms == 0`: fires external MIDI (and any `delayed_synth_cmds`) immediately.
    pub fn play_preview_with_sync(
        &mut self,
        notes: Vec<NotePreview>,
        port_index: usize,
        duration_ms: u64,
        is_mpe: bool,
        member_channels: u8,
        pb_range: u8,
        sync_offset_ms: i32,
        delayed_synth_cmds: Vec<crate::synth::SynthCommand>,
    ) -> Result<(), String> {
        // Only stop any prior external MIDI preview/playback thread; never send
        // AllNotesOff to the internal synth here because callers may have just triggered
        // the internal synth immediately (when sync_offset_ms <= 0).
        self.stop_internal(false);

        if notes.is_empty() && delayed_synth_cmds.is_empty() {
            return Ok(());
        }

        if !notes.is_empty() {
            self.ensure_connection(port_index)?;
        }

        let offset_clamped =
            sync_offset_ms.clamp(MIN_MIDI_SYNC_OFFSET_MS, MAX_MIDI_SYNC_OFFSET_MS);
        let send_midi_now = !notes.is_empty() && offset_clamped >= 0;

        let send_midi_note_ons = move |conn_arc: &std::sync::Arc<std::sync::Mutex<Vec<CachedMidiConnection>>>,
                                       active_notes_arc: &std::sync::Arc<std::sync::Mutex<Vec<(usize, u8, u8)>>>,
                                       notes_slice: &[NotePreview]| {
            if let Ok(mut guard) = conn_arc.lock() {
                if let Some(cached) = guard.iter_mut().find(|c| c.port_index == port_index) {
                    let conn_out = &mut cached.conn;
                    if is_mpe {
                        send_mpe_configuration(conn_out, member_channels.min(15));
                    }

                    for n in notes_slice {
                        let ch = n.channel.as_int();
                        let _ = conn_out.send(&[0xB0 | ch, 101, 0]);
                        let _ = conn_out.send(&[0xB0 | ch, 100, 0]);
                        let _ = conn_out.send(&[0xB0 | ch, 6, pb_range.min(127)]);
                        let _ = conn_out.send(&[0xB0 | ch, 38, 0]);
                    }

                    for n in notes_slice {
                        if let Some(pb_val) = n.pitch_bend {
                            let pb_msg = midly::MidiMessage::PitchBend {
                                bend: midly::PitchBend(midly::num::u14::from(pb_val)),
                            };
                            let bytes = serialize_midi_message(n.channel, &pb_msg);
                            if !bytes.is_empty() {
                                let _ = conn_out.send(&bytes);
                            }
                        }
                        let note_on = midly::MidiMessage::NoteOn {
                            key: n.key,
                            vel: n.velocity,
                        };
                        let bytes = serialize_midi_message(n.channel, &note_on);
                        if !bytes.is_empty() {
                            let _ = conn_out.send(&bytes);
                        }
                        track_midi_note_state(active_notes_arc, port_index, n.channel, &note_on);
                    }
                }
            }
        };

        let active_notes_arc = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        self.active_midi_notes = active_notes_arc.clone();

        if send_midi_now {
            send_midi_note_ons(&self.connections, &active_notes_arc, &notes);
        }
        if offset_clamped == 0 && !delayed_synth_cmds.is_empty() {
            if let Some(tx) = &self.synth_sender {
                for cmd in &delayed_synth_cmds {
                    tx.send(cmd.clone());
                }
            }
        }

        let stop_flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.stop_signal = stop_flag.clone();
        let conn_arc = self.connections.clone();
        let synth_tx = self.synth_sender.clone();
        let synth_cmds_for_thread = if offset_clamped > 0 {
            delayed_synth_cmds
        } else {
            Vec::new()
        };

        let handle = std::thread::spawn(move || {
            let start = std::time::Instant::now();
            let sleep_until = |target: std::time::Instant| -> bool {
                loop {
                    if stop_flag.load(std::sync::atomic::Ordering::SeqCst) {
                        return false;
                    }
                    let now = std::time::Instant::now();
                    if now >= target {
                        return true;
                    }
                    std::thread::park_timeout(target - now);
                }
            };

            let mut midi_sent = send_midi_now;

            if offset_clamped > 0 && !synth_cmds_for_thread.is_empty() {
                let synth_fire_at =
                    start + std::time::Duration::from_millis(offset_clamped as u64);
                if sleep_until(synth_fire_at) {
                    if let Some(tx) = &synth_tx {
                        for cmd in synth_cmds_for_thread {
                            tx.send(cmd);
                        }
                    }
                }
            } else if offset_clamped < 0 && !notes.is_empty() {
                let midi_fire_at =
                    start + std::time::Duration::from_millis((-offset_clamped) as u64);
                if sleep_until(midi_fire_at) {
                    send_midi_note_ons(&conn_arc, &active_notes_arc, &notes);
                    midi_sent = true;
                }
            }

            if midi_sent {
                let note_off_at = start
                    + std::time::Duration::from_millis(
                        duration_ms.saturating_add(offset_clamped.unsigned_abs() as u64),
                    );
                let _ = sleep_until(note_off_at);

                if let Ok(mut guard) = conn_arc.lock() {
                    if let Some(cached) = guard.iter_mut().find(|c| c.port_index == port_index) {
                        for n in &notes {
                            let note_off = midly::MidiMessage::NoteOff {
                                key: n.key,
                                vel: midly::num::u7::from(64),
                            };
                            let bytes = serialize_midi_message(n.channel, &note_off);
                            if !bytes.is_empty() {
                                let _ = cached.conn.send(&bytes);
                            }
                            track_midi_note_state(
                                &active_notes_arc,
                                port_index,
                                n.channel,
                                &note_off,
                            );
                        }
                    }
                }
            }
        });

        self.is_preview = true;
        self.handle = Some(handle);
        Ok(())
    }

    /// Starts a live 120 BPM (500 ms period) calibration pulse firing simultaneously to the
    /// Internal Synth and `cfg.port_index`, reading `live_offset_ms` on every beat so the user
    /// can adjust latency compensation by ear in real time until the flam disappears.
    pub fn start_sync_test(
        &mut self,
        cfg: SyncTestConfig,
        live_offset_ms: std::sync::Arc<std::sync::atomic::AtomicI32>,
    ) -> Result<(), String> {
        self.stop();

        self.ensure_connection(cfg.port_index)?;
        self.last_used_ports = vec![cfg.port_index];

        let stop_flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.stop_signal = stop_flag.clone();

        let active_notes_arc = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        self.active_midi_notes = active_notes_arc.clone();

        let conn_arc = self.connections.clone();
        let synth_tx = self.synth_sender.clone();

        // Prime MPE/RPN once before pulsing
        if !cfg.is_percussion {
            if let Ok(mut guard) = conn_arc.lock() {
                if let Some(cached) = guard.iter_mut().find(|c| c.port_index == cfg.port_index) {
                    let conn_out = &mut cached.conn;
                    if cfg.is_mpe {
                        send_mpe_configuration(conn_out, cfg.member_channels.min(15));
                    }
                    let ch = cfg.midi_channel.as_int();
                    let _ = conn_out.send(&[0xB0 | ch, 101, 0]);
                    let _ = conn_out.send(&[0xB0 | ch, 100, 0]);
                    let _ = conn_out.send(&[0xB0 | ch, 6, cfg.pb_range.min(127)]);
                    let _ = conn_out.send(&[0xB0 | ch, 38, 0]);
                    let pb_center = midly::MidiMessage::PitchBend {
                        bend: midly::PitchBend(midly::num::u14::from(8192)),
                    };
                    let pb_bytes = serialize_midi_message(cfg.midi_channel, &pb_center);
                    if !pb_bytes.is_empty() {
                        let _ = conn_out.send(&pb_bytes);
                    }
                }
            }
        }

        let handle = std::thread::spawn(move || {
            let sleep_until = |target: std::time::Instant| -> bool {
                loop {
                    if stop_flag.load(std::sync::atomic::Ordering::SeqCst) {
                        return false;
                    }
                    let now = std::time::Instant::now();
                    if now >= target {
                        return true;
                    }
                    std::thread::park_timeout(target - now);
                }
            };

            let send_midi_on = || {
                let note_on = midly::MidiMessage::NoteOn {
                    key: cfg.midi_note,
                    vel: midly::num::u7::from(100),
                };
                let bytes = serialize_midi_message(cfg.midi_channel, &note_on);
                if !bytes.is_empty() {
                    if let Ok(mut guard) = conn_arc.lock() {
                        if let Some(cached) =
                            guard.iter_mut().find(|c| c.port_index == cfg.port_index)
                        {
                            let _ = cached.conn.send(&bytes);
                        }
                    }
                }
                track_midi_note_state(&active_notes_arc, cfg.port_index, cfg.midi_channel, &note_on);
            };

            let send_midi_off = || {
                let note_off = midly::MidiMessage::NoteOff {
                    key: cfg.midi_note,
                    vel: midly::num::u7::from(64),
                };
                let bytes = serialize_midi_message(cfg.midi_channel, &note_off);
                if !bytes.is_empty() {
                    if let Ok(mut guard) = conn_arc.lock() {
                        if let Some(cached) =
                            guard.iter_mut().find(|c| c.port_index == cfg.port_index)
                        {
                            let _ = cached.conn.send(&bytes);
                        }
                    }
                }
                track_midi_note_state(
                    &active_notes_arc,
                    cfg.port_index,
                    cfg.midi_channel,
                    &note_off,
                );
            };

            let send_synth_on = || {
                if let Some(tx) = &synth_tx {
                    tx.send(crate::synth::SynthCommand::SetActivePart(
                        cfg.part_idx as u8,
                    ));
                    if cfg.is_percussion {
                        tx.send(crate::synth::SynthCommand::TriggerDrum {
                            gm_drum_note: cfg.gm_drum_note,
                            velocity: 0.85,
                        });
                    } else {
                        tx.send(crate::synth::SynthCommand::TriggerString {
                            string_idx: 1,
                            freq_hz: cfg.freq_hz,
                            velocity: 0.85,
                            pluck_pos: 0.12,
                            palm_mute: 0.45,
                            harmonic_node: None,
                        });
                    }
                }
            };

            let send_synth_off = || {
                if !cfg.is_percussion {
                    if let Some(tx) = &synth_tx {
                        tx.send(crate::synth::SynthCommand::SetActivePart(
                            cfg.part_idx as u8,
                        ));
                        tx.send(crate::synth::SynthCommand::MuteString {
                            string_idx: 1,
                            release_rate: 0.96,
                        });
                    }
                }
            };

            let mut next_beat = std::time::Instant::now();
            while !stop_flag.load(std::sync::atomic::Ordering::SeqCst) {
                let offset_ms = live_offset_ms
                    .load(std::sync::atomic::Ordering::Relaxed)
                    .clamp(MIN_MIDI_SYNC_OFFSET_MS, MAX_MIDI_SYNC_OFFSET_MS);

                if offset_ms > 0 {
                    send_midi_on();
                    let synth_at = next_beat + std::time::Duration::from_millis(offset_ms as u64);
                    if !sleep_until(synth_at) {
                        break;
                    }
                    send_synth_on();
                } else if offset_ms < 0 {
                    send_synth_on();
                    let midi_at = next_beat + std::time::Duration::from_millis((-offset_ms) as u64);
                    if !sleep_until(midi_at) {
                        break;
                    }
                    send_midi_on();
                } else {
                    send_midi_on();
                    send_synth_on();
                }

                let release_at = next_beat
                    + std::time::Duration::from_millis(120 + offset_ms.unsigned_abs() as u64);
                if !sleep_until(release_at) {
                    break;
                }
                send_midi_off();
                send_synth_off();

                next_beat += std::time::Duration::from_millis(500);
                let now = std::time::Instant::now();
                if next_beat < now {
                    next_beat = now;
                }
                if !sleep_until(next_beat) {
                    break;
                }
            }

            send_midi_off();
            if let Some(tx) = &synth_tx {
                tx.all_notes_off();
            }
        });

        self.is_sync_test = true;
        self.handle = Some(handle);
        Ok(())
    }

    /// Sends an immediate Note On message (with optional pitch bend for microtones) for live playing.
    pub fn send_live_note_on(
        &mut self,
        port_index: usize,
        channel: midly::num::u4,
        key: midly::num::u7,
        velocity: midly::num::u7,
        pitch_bend: Option<u16>,
        is_mpe: bool,
        member_channels: u8,
        pb_range: u8,
    ) -> Result<(), String> {
        if cfg!(test) {
            return Ok(());
        }
        self.ensure_connection(port_index)?;

        let mut guard = self
            .connections
            .lock()
            .map_err(|_| String::from("MIDI connection lock poisoned"))?;
        if let Some(cached) = guard.iter_mut().find(|c| c.port_index == port_index) {
            let conn_out = &mut cached.conn;
            if is_mpe {
                send_mpe_configuration(conn_out, member_channels.min(15));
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
                let bytes = serialize_midi_message(channel, &pb_msg);
                if !bytes.is_empty() {
                    let _ = conn_out.send(&bytes);
                }
            }

            let note_on = midly::MidiMessage::NoteOn {
                key,
                vel: velocity,
            };
            let bytes = serialize_midi_message(channel, &note_on);
            if !bytes.is_empty() {
                let _ = conn_out.send(&bytes);
            }
        }
        Ok(())
    }

    /// Sends an immediate Note Off message for live playing.
    pub fn send_live_note_off(
        &mut self,
        port_index: usize,
        channel: midly::num::u4,
        key: midly::num::u7,
    ) -> Result<(), String> {
        if cfg!(test) {
            return Ok(());
        }
        self.ensure_connection(port_index)?;

        let mut guard = self
            .connections
            .lock()
            .map_err(|_| String::from("MIDI connection lock poisoned"))?;
        if let Some(cached) = guard.iter_mut().find(|c| c.port_index == port_index) {
            let conn_out = &mut cached.conn;
            let note_off = midly::MidiMessage::NoteOff {
                key,
                vel: midly::num::u7::from(64),
            };
            let bytes = serialize_midi_message(channel, &note_off);
            if !bytes.is_empty() {
                let _ = conn_out.send(&bytes);
            }
        }
        Ok(())
    }

    /// Sends All Notes Off and All Sound Off to all 16 MIDI channels.
    pub fn all_notes_off(&mut self, port_index: usize) -> Result<(), String> {
        if cfg!(test) {
            return Ok(());
        }
        self.ensure_connection(port_index)?;

        let mut guard = self
            .connections
            .lock()
            .map_err(|_| String::from("MIDI connection lock poisoned"))?;
        if let Some(cached) = guard.iter_mut().find(|c| c.port_index == port_index) {
            let conn_out = &mut cached.conn;
            for ch in 0..16 {
                let _ = conn_out.send(&[0xB0 | ch, 123, 0]); // All Notes Off
                let _ = conn_out.send(&[0xB0 | ch, 120, 0]); // All Sound Off
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mnx::MnxDocument;

    #[test]
    fn test_generate_midi_output() {
        let yaml = include_str!("../examples/example.yaml");
        let doc = serde_saphyr::from_str::<MnxDocument>(yaml).expect("Should parse");
        let smf = generate_midi(&doc, MidiOptions::default());
        assert_eq!(smf.tracks.len(), 1);
        let track = &smf.tracks[0];

        let has_pitch_bend = track.iter().any(|ev| {
            matches!(
                ev.kind,
                TrackEventKind::Midi {
                    message: MidiMessage::PitchBend { .. },
                    ..
                }
            )
        });
        assert!(
            has_pitch_bend,
            "Should generate pitch bend events for microtonal tuning"
        );
    }

    #[test]
    fn test_calculate_pitch_bend() {
        // Neutral (0 semitone diff) -> 8192
        assert_eq!(calculate_pitch_bend(0.0, 48), 8192);
        assert_eq!(calculate_pitch_bend(0.0, 2), 8192);

        // Max upward (+48 semitones on +/-48 range) -> 16383 (clamped)
        assert_eq!(calculate_pitch_bend(48.0, 48), 16383);

        // Max downward (-48 semitones on +/-48 range) -> 0
        assert_eq!(calculate_pitch_bend(-48.0, 48), 0);

        // Half semitone on +/- 48 range -> 8192 + (0.5 / 48) * 8192 = 8192 + 85 = 8277
        assert_eq!(calculate_pitch_bend(0.5, 48), 8277);
    }

    #[test]
    fn test_generate_midi_mpe_output() {
        let yaml = include_str!("../examples/example.yaml");
        let doc = serde_saphyr::from_str::<MnxDocument>(yaml).expect("Should parse");
        let mpe_opts = MidiOptions::mpe_default();
        assert_eq!(mpe_opts.pitch_bend_range, 48);
        assert!(mpe_opts.is_mpe);

        let smf = generate_midi(&doc, mpe_opts);
        assert_eq!(smf.tracks.len(), 1);
        let track = &smf.tracks[0];

        // Verify MPE Configuration message is sent on channel 0 (Master channel): CC 100 = 6, CC 6 = 8 (for 8-string Kite Guitar)
        let has_mpe_config = track.iter().any(|ev| {
            if let TrackEventKind::Midi { channel, message } = &ev.kind {
                if channel.as_int() == 0 {
                    if let MidiMessage::Controller { controller, value } = message {
                        return controller.as_int() == 100 && value.as_int() == 6;
                    }
                }
            }
            false
        });
        assert!(
            has_mpe_config,
            "MPE track must include MPE Configuration Message (RPN 6) on Master Channel 1"
        );

        // Verify member channels use pitch bend sensitivity of 48: CC 6 = 48
        let has_pb_range_48 = track.iter().any(|ev| {
            if let TrackEventKind::Midi { channel, message } = &ev.kind {
                if channel.as_int() > 0 {
                    if let MidiMessage::Controller { controller, value } = message {
                        return controller.as_int() == 6 && value.as_int() == 48;
                    }
                }
            }
            false
        });
        assert!(
            has_pb_range_48,
            "MPE member channels must have pitch bend range set to 48"
        );

        // Verify notes are assigned to MPE member channels (Channels 1..8, i.e. MIDI channels 2..9)
        let member_note_on_found = track.iter().any(|ev| {
            if let TrackEventKind::Midi { channel, message } = &ev.kind {
                if channel.as_int() >= 1 && channel.as_int() <= 8 {
                    return matches!(message, MidiMessage::NoteOn { .. });
                }
            }
            false
        });
        assert!(
            member_note_on_found,
            "NoteOn events must be sent on MPE member channels (>= 1)"
        );
    }

    #[test]
    fn test_serialize_midi_message() {
        let note_on = MidiMessage::NoteOn {
            key: midly::num::u7::from(60),
            vel: midly::num::u7::from(100),
        };
        let bytes = serialize_midi_message(midly::num::u4::from(2), &note_on);
        assert_eq!(bytes, vec![0x92, 60, 100]);

        let note_off = MidiMessage::NoteOff {
            key: midly::num::u7::from(60),
            vel: midly::num::u7::from(64),
        };
        let bytes_off = serialize_midi_message(midly::num::u4::from(0), &note_off);
        assert_eq!(bytes_off, vec![0x80, 60, 64]);

        let pb = MidiMessage::PitchBend {
            bend: midly::PitchBend(midly::num::u14::from(8192)),
        };
        let bytes_pb = serialize_midi_message(midly::num::u4::from(5), &pb);
        assert_eq!(bytes_pb, vec![0xE5, 0x00, 0x40]);
    }

    #[test]
    fn test_midi_player_initial_state() {
        let player = MidiPlayer::new();
        assert!(!player.is_playing());
    }

    #[test]
    fn test_generate_midi_start_event_idx() {
        let yaml = include_str!("../examples/example.yaml");
        let doc = serde_saphyr::from_str::<MnxDocument>(yaml).expect("Should parse");
        let full_smf = generate_midi(&doc, MidiOptions::default());
        let full_note_ons = full_smf.tracks[0]
            .iter()
            .filter(|ev| {
                matches!(
                    ev.kind,
                    TrackEventKind::Midi {
                        message: MidiMessage::NoteOn { .. },
                        ..
                    }
                )
            })
            .count();

        let partial_options = MidiOptions {
            start_event_idx: Some(1),
            ..Default::default()
        };
        let partial_smf = generate_midi(&doc, partial_options);
        let partial_note_ons = partial_smf.tracks[0]
            .iter()
            .filter(|ev| {
                matches!(
                    ev.kind,
                    TrackEventKind::Midi {
                        message: MidiMessage::NoteOn { .. },
                        ..
                    }
                )
            })
            .count();

        assert!(
            partial_note_ons < full_note_ons,
            "Partial playback should have fewer NoteOn events"
        );
        assert!(
            partial_note_ons > 0,
            "Partial playback should have remaining NoteOn events"
        );
    }

    #[test]
    fn test_generate_playback_track_event_markers() {
        let yaml = include_str!("../examples/example.yaml");
        let doc = serde_saphyr::from_str::<MnxDocument>(yaml).expect("Should parse");
        let (track, ppq) = generate_playback_track(&doc, MidiOptions::default());
        assert_eq!(ppq, 480.0);

        let markers: Vec<usize> = track
            .iter()
            .filter_map(|ev| {
                if let PlaybackEventKind::EventMarker(idx) = ev.kind {
                    Some(idx)
                } else {
                    None
                }
            })
            .collect();

        // example.yaml has 2 measures of notes
        assert!(
            !markers.is_empty(),
            "Playback track must contain score event markers"
        );
        assert_eq!(markers[0], 0, "First marker must be event 0");
        // Verify monotonically increasing event indices 0, 1, 2, ...
        for (i, &m) in markers.iter().enumerate() {
            assert_eq!(m, i, "Markers must match sequential event indices");
        }
    }

    #[test]
    fn test_generate_playback_track_partial_start() {
        let yaml = include_str!("../examples/example.yaml");
        let doc = serde_saphyr::from_str::<MnxDocument>(yaml).expect("Should parse");
        // Start playback from event 3
        let options = MidiOptions {
            start_event_idx: Some(3),
            ..Default::default()
        };
        let (track, _) = generate_playback_track(&doc, options);

        let markers: Vec<usize> = track
            .iter()
            .filter_map(|ev| {
                if let PlaybackEventKind::EventMarker(idx) = ev.kind {
                    Some(idx)
                } else {
                    None
                }
            })
            .collect();

        assert!(!markers.is_empty());
        assert_eq!(
            markers[0], 3,
            "First event marker must be the requested start_event_idx"
        );

        // The first playback event (or marker) for event 3 must start at delta 0
        let first_marker_event = track
            .iter()
            .find(|ev| matches!(ev.kind, PlaybackEventKind::EventMarker(3)))
            .unwrap();
        assert_eq!(
            first_marker_event.delta_ticks, 0,
            "First note/marker of partial playback must start at tick 0"
        );

        // Subsequent markers must have non-zero total delta advance
        if markers.len() > 1 {
            let second_marker_idx = track
                .iter()
                .position(|ev| matches!(ev.kind, PlaybackEventKind::EventMarker(4)))
                .unwrap();
            let accumulated_ticks: u32 = track[..=second_marker_idx]
                .iter()
                .map(|ev| ev.delta_ticks)
                .sum();
            assert!(
                accumulated_ticks > 0,
                "Subsequent events must have positive accumulated delta ticks"
            );
        }
    }

    #[test]
    fn test_playback_track_grace_notes_timing() {
        let yaml = r#"
mnx:
  version: 1
global:
  measures:
    - time: { count: 4, unit: 4 }
parts:
  - id: part1
    name: Guitar
    measures:
      - sequences:
          - content:
              - type: grace
                content:
                  - duration: { base: eighth }
                    notes:
                      - pitch: { step: G, octave: 4 }
                        string: 1
                        fret: 3
                  - duration: { base: eighth }
                    notes:
                      - pitch: { step: A, octave: 4 }
                        string: 1
                        fret: 5
              - duration: { base: quarter }
                notes:
                  - pitch: { step: B, octave: 4 }
                    string: 1
                    fret: 7
              - duration: { base: quarter }
                notes:
                  - pitch: { step: C, octave: 5 }
                    string: 1
                    fret: 8
"#;
        let doc = serde_saphyr::from_str::<MnxDocument>(yaml).expect("Should parse");
        let (track, ppq) = generate_playback_track(&doc, MidiOptions::default());
        assert_eq!(ppq, 480.0);

        let mut marker_ticks: std::collections::HashMap<usize, u32> = std::collections::HashMap::new();
        let mut curr_tick = 0;
        for ev in &track {
            curr_tick += ev.delta_ticks;
            if let PlaybackEventKind::EventMarker(idx) = ev.kind {
                marker_ticks.insert(idx, curr_tick);
            }
        }

        assert_eq!(marker_ticks.get(&0), Some(&0), "Grace 1 at tick 0");
        assert_eq!(marker_ticks.get(&1), Some(&40), "Grace 2 at tick 40");
        assert_eq!(marker_ticks.get(&2), Some(&80), "Quarter 1 at tick 80");
        assert_eq!(marker_ticks.get(&3), Some(&480), "Quarter 2 at tick 480 - unaffected by grace notes!");
    }

    #[test]
    fn test_playback_track_grace_notes_steals_from_prior_note() {
        let yaml = r#"
mnx:
  version: 1
global:
  measures:
    - time: { count: 4, unit: 4 }
parts:
  - id: part1
    name: Guitar
    measures:
      - sequences:
          - content:
              - duration: { base: quarter }
                notes:
                  - pitch: { step: E, octave: 4 }
                    _x:
                      string: 1
                      fret: 0
              - type: grace
                content:
                  - duration: { base: eighth }
                    notes:
                      - pitch: { step: G, octave: 4 }
                        _x:
                          string: 1
                          fret: 3
                  - duration: { base: eighth }
                    notes:
                      - pitch: { step: A, octave: 4 }
                        _x:
                          string: 1
                          fret: 5
              - duration: { base: quarter }
                notes:
                  - pitch: { step: B, octave: 4 }
                    _x:
                      string: 1
                      fret: 7
              - duration: { base: quarter }
                notes:
                  - pitch: { step: C, octave: 5 }
                    _x:
                      string: 1
                      fret: 8
"#;
        let doc = serde_saphyr::from_str::<MnxDocument>(yaml).expect("Should parse");
        let (track, ppq) = generate_playback_track(&doc, MidiOptions::default());
        assert_eq!(ppq, 480.0);

        let mut marker_ticks: std::collections::HashMap<usize, u32> = std::collections::HashMap::new();
        let mut curr_tick = 0;
        let mut note_offs: Vec<(u32, u8)> = Vec::new();
        for ev in &track {
            curr_tick += ev.delta_ticks;
            match &ev.kind {
                PlaybackEventKind::EventMarker(idx) => {
                    marker_ticks.insert(*idx, curr_tick);
                }
                PlaybackEventKind::Midi { message: midly::MidiMessage::NoteOff { key, .. }, .. } => {
                    note_offs.push((curr_tick, key.as_int()));
                }
                _ => {}
            }
        }

        // Quarter 1 (prior note) starts at tick 0
        assert_eq!(marker_ticks.get(&0), Some(&0), "Quarter 1 starts at tick 0");
        // Grace 1 starts at tick 400 (steals 80 ticks from Quarter 1: 480 - 80 = 400)
        assert_eq!(marker_ticks.get(&1), Some(&400), "Grace 1 starts at tick 400");
        // Grace 2 starts at tick 440
        assert_eq!(marker_ticks.get(&2), Some(&440), "Grace 2 starts at tick 440");
        // Quarter 2 starts at tick 480 (EXACT on-beat nominal start!)
        assert_eq!(marker_ticks.get(&3), Some(&480), "Quarter 2 starts at tick 480 on beat");
        // Quarter 3 starts at tick 960 (EXACT on-beat nominal start!)
        assert_eq!(marker_ticks.get(&4), Some(&960), "Quarter 3 starts at tick 960");

        // Quarter 1 (E4 = 64) has NoteOff at tick 400!
        // Grace 1 (G4 = 67) NoteOff at tick 440
        // Grace 2 (A4 = 69) NoteOff at tick 480
        // Quarter 2 (B4 = 71) NoteOff at tick 960 (full 480 duration!)
        assert!(note_offs.iter().any(|&(t, k)| t == 400 && k == 64), "Quarter 1 NoteOff at 400");
        assert!(note_offs.iter().any(|&(t, k)| t == 440 && k == 67), "Grace 1 NoteOff at 440");
        assert!(note_offs.iter().any(|&(t, k)| t == 480 && k == 69), "Grace 2 NoteOff at 480");
        assert!(note_offs.iter().any(|&(t, k)| t == 960 && k == 71), "Quarter 2 NoteOff at 960");
    }

    #[test]
    fn test_playback_track_grace_notes_across_measure_boundary() {
        let yaml = r#"
mnx:
  version: 1
global:
  measures:
    - time: { count: 4, unit: 4 }
    - time: { count: 4, unit: 4 }
parts:
  - id: part1
    name: Guitar
    measures:
      - sequences:
          - content:
              - duration: { base: quarter }
                notes: [{ pitch: { step: E, octave: 4 }, _x: { string: 1, fret: 0 } }]
              - duration: { base: quarter }
                notes: [{ pitch: { step: E, octave: 4 }, _x: { string: 1, fret: 0 } }]
              - duration: { base: quarter }
                notes: [{ pitch: { step: E, octave: 4 }, _x: { string: 1, fret: 0 } }]
              - duration: { base: quarter }
                notes: [{ pitch: { step: E, octave: 4 }, _x: { string: 1, fret: 0 } }]
      - sequences:
          - content:
              - type: grace
                content:
                  - duration: { base: eighth }
                    notes: [{ pitch: { step: G, octave: 4 }, _x: { string: 1, fret: 3 } }]
                  - duration: { base: eighth }
                    notes: [{ pitch: { step: A, octave: 4 }, _x: { string: 1, fret: 5 } }]
              - duration: { base: quarter }
                notes: [{ pitch: { step: B, octave: 4 }, _x: { string: 1, fret: 7 } }]
              - duration: { base: quarter }
                notes: [{ pitch: { step: C, octave: 5 }, _x: { string: 1, fret: 8 } }]
              - duration: { base: quarter }
                notes: [{ pitch: { step: D, octave: 5 }, _x: { string: 1, fret: 10 } }]
              - duration: { base: quarter }
                notes: [{ pitch: { step: E, octave: 5 }, _x: { string: 1, fret: 12 } }]
"#;
        let doc = serde_saphyr::from_str::<MnxDocument>(yaml).expect("Should parse");
        let (track, ppq) = generate_playback_track(&doc, MidiOptions::default());
        assert_eq!(ppq, 480.0);

        let mut marker_ticks: std::collections::HashMap<usize, u32> = std::collections::HashMap::new();
        let mut curr_tick = 0;
        let mut note_offs: Vec<(u32, u8)> = Vec::new();
        for ev in &track {
            curr_tick += ev.delta_ticks;
            match &ev.kind {
                PlaybackEventKind::EventMarker(idx) => {
                    marker_ticks.insert(*idx, curr_tick);
                }
                PlaybackEventKind::Midi { message: midly::MidiMessage::NoteOff { key, .. }, .. } => {
                    note_offs.push((curr_tick, key.as_int()));
                }
                _ => {}
            }
        }

        // Measure 1 notes: 0, 480, 960, 1440
        // Measure 1 note 4: nominal 1440..1920. Stolen 80 ticks: ends at 1840!
        // Grace 1 (index 4): starts at 1840
        // Grace 2 (index 5): starts at 1880
        // Measure 2 note 1 (index 6): starts at EXACTLY 1920 (measure 2 downbeat!)
        assert_eq!(marker_ticks.get(&3), Some(&1440), "M1 Note 4 starts at 1440");
        assert_eq!(marker_ticks.get(&4), Some(&1840), "Grace 1 starts at 1840");
        assert_eq!(marker_ticks.get(&5), Some(&1880), "Grace 2 starts at 1880");
        assert_eq!(marker_ticks.get(&6), Some(&1920), "M2 Note 1 starts on downbeat at 1920");

        assert!(note_offs.iter().any(|&(t, k)| t == 1840 && k == 64), "M1 Note 4 NoteOff at 1840");
        assert!(note_offs.iter().any(|&(t, k)| t == 1880 && k == 67), "Grace 1 NoteOff at 1880");
        assert!(note_offs.iter().any(|&(t, k)| t == 1920 && k == 69), "Grace 2 NoteOff at 1920");
        assert!(note_offs.iter().any(|&(t, k)| t == 2400 && k == 71), "M2 Note 1 NoteOff at 2400 (full 480 duration)");
    }

    #[test]
    fn test_harmonic_midi_rendering() {
        let yaml = r#"
mnx:
  version: 1
global:
  measures:
    - time: { count: 4, unit: 4 }
parts:
  - name: "Standard Guitar"
    _x:
      microFretDivisions: 12
      fretStepMultiplier: 1
      tuning:
        - string: 1
          pitch: { step: E, octave: 4 }
    measures:
      - sequences:
          - content:
              # Harmonic 1: touch 12.0 -> sounding E5 (MIDI 76). Without harmonic, fret 12 is E5 (MIDI 76).
              - duration: { base: quarter }
                notes:
                  - pitch: { step: E, octave: 4 }
                    _x:
                      string: 1
                      fret: 12
                      harmonic:
                        touch: 12.0
                        soundingNote:
                          pitch: { step: E, octave: 5 }
              # Harmonic 2: touch 7.0 -> sounding B5 (MIDI 83). Without harmonic, fret 7 is B4 (MIDI 71)!
              - duration: { base: quarter }
                notes:
                  - pitch: { step: E, octave: 4 }
                    _x:
                      string: 1
                      fret: 7
                      harmonic:
                        touch: 7.0
                        soundingNote:
                          pitch: { step: B, alter: 0.02, octave: 5 }
              # Harmonic 3: touch 5.0 -> sounding E6 (MIDI 88). Without harmonic, fret 5 is A4 (MIDI 69)!
              - duration: { base: quarter }
                notes:
                  - pitch: { step: E, octave: 4 }
                    _x:
                      string: 1
                      fret: 5
                      harmonic:
                        touch: 5.0
                        soundingNote:
                          pitch: { step: E, octave: 6 }
              # Harmonic 4: touch 3.9 -> sounding G6 (alter 0.863, MIDI ~92). Without harmonic, fret 4 is G#4 (MIDI 68)!
              - duration: { base: quarter }
                notes:
                  - pitch: { step: E, octave: 4 }
                    _x:
                      string: 1
                      fret: 4
                      harmonic:
                        touch: 3.9
                        soundingNote:
                          pitch: { step: G, alter: 0.863, octave: 6 }
"#;
        let doc = serde_saphyr::from_str::<MnxDocument>(yaml).expect("Should parse");
        let (track, ppq) = generate_playback_track(&doc, MidiOptions::default());
        assert_eq!(ppq, 480.0);

        let mut note_ons: Vec<(u32, u8)> = Vec::new();
        let mut note_offs: Vec<(u32, u8)> = Vec::new();
        let mut curr_tick = 0;
        for ev in &track {
            curr_tick += ev.delta_ticks;
            match &ev.kind {
                PlaybackEventKind::Midi {
                    message: midly::MidiMessage::NoteOn { key, vel },
                    ..
                } => {
                    if vel.as_int() > 0 {
                        note_ons.push((curr_tick, key.as_int()));
                    } else {
                        note_offs.push((curr_tick, key.as_int()));
                    }
                }
                PlaybackEventKind::Midi {
                    message: midly::MidiMessage::NoteOff { key, .. },
                    ..
                } => {
                    note_offs.push((curr_tick, key.as_int()));
                }
                _ => {}
            }
        }

        // 4 quarter notes: starts at 0, 480, 960, 1440
        assert_eq!(note_ons.len(), 4);
        assert_eq!(note_ons[0], (0, 76), "Harmonic 1 sounds E5 (MIDI 76)");
        assert_eq!(
            note_ons[1],
            (480, 83),
            "Harmonic 2 sounds B5 (MIDI 83, not fretted B4 71)"
        );
        assert_eq!(
            note_ons[2],
            (960, 88),
            "Harmonic 3 sounds E6 (MIDI 88, not fretted A4 69)"
        );
        assert_eq!(
            note_ons[3],
            (1440, 92),
            "Harmonic 4 sounds G#6 (MIDI 92, not fretted G#4 68)"
        );

        // Durations: each quarter note has 480 ticks duration
        assert_eq!(note_offs.len(), 4);
        assert_eq!(note_offs[0], (480, 76), "Harmonic 1 ends at 480");
        assert_eq!(note_offs[1], (960, 83), "Harmonic 2 ends at 960");
        assert_eq!(note_offs[2], (1440, 88), "Harmonic 3 ends at 1440");
        assert_eq!(note_offs[3], (1920, 92), "Harmonic 4 ends at 1920");
    }

    #[test]
    fn test_harmonic_tied_midi_rendering() {
        let yaml = r#"
mnx:
  version: 1
global:
  measures:
    - time: { count: 4, unit: 4 }
parts:
  - name: "Standard Guitar"
    _x:
      microFretDivisions: 12
      fretStepMultiplier: 1
      tuning:
        - string: 1
          pitch: { step: E, octave: 4 }
    measures:
      - sequences:
          - content:
              - duration: { base: half }
                notes:
                  - id: h1
                    pitch: { step: E, octave: 4 }
                    ties: [{ target: h2 }]
                    _x:
                      string: 1
                      fret: 7
                      harmonic:
                        touch: 7.0
                        soundingNote:
                          pitch: { step: B, alter: 0.02, octave: 5 }
              - duration: { base: half }
                notes:
                  - id: h2
                    pitch: { step: E, octave: 4 }
                    _x:
                      string: 1
                      fret: 7
                      harmonic:
                        touch: 7.0
                        soundingNote:
                          pitch: { step: B, alter: 0.02, octave: 5 }
"#;
        let doc = serde_saphyr::from_str::<MnxDocument>(yaml).expect("Should parse");
        let (track, _) = generate_playback_track(&doc, MidiOptions::default());

        let mut note_ons: Vec<(u32, u8)> = Vec::new();
        let mut note_offs: Vec<(u32, u8)> = Vec::new();
        let mut curr_tick = 0;
        for ev in &track {
            curr_tick += ev.delta_ticks;
            match &ev.kind {
                PlaybackEventKind::Midi {
                    message: midly::MidiMessage::NoteOn { key, vel },
                    ..
                } => {
                    if vel.as_int() > 0 {
                        note_ons.push((curr_tick, key.as_int()));
                    } else {
                        note_offs.push((curr_tick, key.as_int()));
                    }
                }
                PlaybackEventKind::Midi {
                    message: midly::MidiMessage::NoteOff { key, .. },
                    ..
                } => {
                    note_offs.push((curr_tick, key.as_int()));
                }
                _ => {}
            }
        }

        // Tied harmonic: Only one NoteOn at tick 0 (key 83 = B5), and one NoteOff at tick 1920 (end of measure / both half notes)
        assert_eq!(note_ons.len(), 1, "Only one NoteOn for tied harmonic");
        assert_eq!(note_ons[0], (0, 83));
        assert_eq!(note_offs.len(), 1, "Only one NoteOff for tied harmonic");
        assert_eq!(
            note_offs[0],
            (1920, 83),
            "NoteOff sustained until end of tied note"
        );
    }

    #[test]
    fn test_example_harmonics_yaml_midi_rendering() {
        let yaml = include_str!("../examples/example_harmonics.yaml");
        let doc = serde_saphyr::from_str::<MnxDocument>(yaml).expect("Should parse");
        let (track, ppq) = generate_playback_track(&doc, MidiOptions::default());
        assert_eq!(ppq, 480.0);

        let note_ons: Vec<(u32, u8)> = track
            .iter()
            .scan(0, |curr_tick, ev| {
                *curr_tick += ev.delta_ticks;
                Some((*curr_tick, ev))
            })
            .filter_map(|(tick, ev)| {
                if let PlaybackEventKind::Midi {
                    message: midly::MidiMessage::NoteOn { key, vel },
                    ..
                } = ev.kind
                {
                    if vel.as_int() > 0 {
                        Some((tick, key.as_int()))
                    } else {
                        None
                    }
                } else {
                    None
                }
            })
            .collect();

        // Measure 1 notes (first 4 NoteOns):
        // ev1: E5 (76)
        // ev2: B5 (83)
        // ev3: E6 (88)
        // ev4: G#6 (92)
        assert_eq!(note_ons[0], (0, 76));
        assert_eq!(note_ons[1], (480, 83));
        assert_eq!(note_ons[2], (960, 88));
        assert_eq!(note_ons[3], (1440, 92));
    }

    #[test]
    fn test_compute_flattened_measures_endings() {
        let yaml = include_str!("../examples/example_endings.yaml");
        let doc: MnxDocument = serde_saphyr::from_str(yaml).unwrap();
        let flattened = compute_flattened_measures(&doc.global, 6);
        assert_eq!(flattened, vec![0, 1, 2, 0, 1, 2, 0, 3, 4, 5]);
    }

    #[test]
    fn test_compute_flattened_measures_simple_endings() {
        let yaml = r#"
mnx:
  version: 1
global:
  measures:
    - repeatStart: {}
      time: { count: 4, unit: 4 }
    - ending: { duration: 1, numbers: [1] }
      repeatEnd: {}
    - ending: { duration: 1, numbers: [2] }
      repeatEnd: {}
    - ending: { duration: 1, numbers: [3], open: true }
parts:
  - measures:
      - sequences: []
      - sequences: []
      - sequences: []
      - sequences: []
"#;
        let doc: MnxDocument = serde_saphyr::from_str(yaml).unwrap();
        let flattened = compute_flattened_measures(&doc.global, 4);
        assert_eq!(flattened, vec![0, 1, 0, 2, 0, 3]);
    }

    #[test]
    fn test_compute_flattened_measures_standard_repeat() {
        let yaml = r#"
mnx:
  version: 1
global:
  measures:
    - repeatStart: {}
      time: { count: 4, unit: 4 }
    - {}
    - repeatEnd: { times: 2 }
    - {}
parts:
  - measures:
      - sequences: []
      - sequences: []
      - sequences: []
      - sequences: []
"#;
        let doc: MnxDocument = serde_saphyr::from_str(yaml).unwrap();
        let flattened = compute_flattened_measures(&doc.global, 4);
        assert_eq!(flattened, vec![0, 1, 2, 0, 1, 2, 3]);
    }

    #[test]
    fn test_playback_track_endings_example() {
        let yaml = include_str!("../examples/example_endings.yaml");
        let doc: MnxDocument = serde_saphyr::from_str(yaml).unwrap();
        let (track, _) = generate_playback_track(&doc, MidiOptions::default());

        let markers: Vec<usize> = track
            .iter()
            .filter_map(|ev| {
                if let PlaybackEventKind::EventMarker(idx) = ev.kind {
                    Some(idx)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(markers, vec![0, 1, 2, 3, 0, 1, 2, 3, 0, 4, 5, 6, 7]);
    }

    #[test]
    fn test_phase4_tab_playback_generates_synth_commands_and_drums() {
        let yaml = r#"
mnx:
  version: 1
global:
  measures:
    - time: { count: 4, unit: 4 }
parts:
  - name: "Guitar"
    _x:
      microFretDivisions: 12
      fretStepMultiplier: 1
      tuning:
        - string: 1
          pitch: { step: E, octave: 4 }
    measures:
      - sequences:
          - content:
              - duration: { base: quarter }
                notes: [{ pitch: { step: E, octave: 4 }, _x: { string: 1, fret: 0 } }]
              - duration: { base: quarter }
                notes: [{ pitch: { step: G, octave: 4 }, _x: { string: 1, fret: 3 } }]
  - name: "Drums"
    kit:
      snare: { name: "Snare", line: 3, sound: 38 }
      kick: { name: "Kick", line: 5, sound: 36 }
    measures:
      - sequences:
          - content:
              - duration: { base: quarter }
                kitNotes: [{ kitComponent: kick }]
              - duration: { base: quarter }
                kitNotes: [{ kitComponent: snare }]
"#;
        let doc: MnxDocument = serde_saphyr::from_str(yaml).unwrap();
        let (track, _) = generate_playback_track(&doc, MidiOptions::default());

        let synth_cmds: Vec<&crate::synth::SynthCommand> = track
            .iter()
            .filter_map(|ev| match &ev.kind {
                PlaybackEventKind::Synth(cmd) => Some(cmd),
                _ => None,
            })
            .collect();

        assert!(
            !synth_cmds.is_empty(),
            "Playback track must include SynthCommand events"
        );
        let has_string_trigger = synth_cmds.iter().any(|cmd| {
            matches!(
                cmd,
                crate::synth::SynthCommand::TriggerString {
                    string_idx: 1,
                    ..
                }
            )
        });
        assert!(
            has_string_trigger,
            "Must generate TriggerString for Guitar part"
        );

        // Test multi-part track with drums
        let configs = vec![
            PartMidiConfig {
                part_idx: 0,
                port_index: 0,
                pitch_bend_range: 2,
                string_to_channel: HashMap::new(),
                is_mpe: false,
                is_percussion: false,
                percussion_channel: midly::num::u4::from(9),
                use_internal_synth: true,
                use_external_midi: true,
                midi_sync_offset_ms: 0,
            },
            PartMidiConfig {
                part_idx: 1,
                port_index: 0,
                pitch_bend_range: 2,
                string_to_channel: HashMap::new(),
                is_mpe: false,
                is_percussion: true,
                percussion_channel: midly::num::u4::from(9),
                use_internal_synth: true,
                use_external_midi: true,
                midi_sync_offset_ms: 0,
            },
        ];
        let (multi_track, _) = generate_multi_part_playback_track(
            &doc,
            &configs,
            120.0,
            midly::num::u15::from(480),
            0,
            None,
        );

        let multi_synth_cmds: Vec<&crate::synth::SynthCommand> = multi_track
            .iter()
            .filter_map(|ev| match &ev.kind {
                MultiPartPlaybackEventKind::Synth(cmd) => Some(cmd),
                _ => None,
            })
            .collect();

        assert!(
            multi_synth_cmds.iter().any(|cmd| matches!(
                cmd,
                crate::synth::SynthCommand::TriggerDrum {
                    gm_drum_note: 36,
                    ..
                }
            )),
            "MultiPart playback must emit Kick (36) SynthCommand"
        );
        assert!(
            multi_synth_cmds.iter().any(|cmd| matches!(
                cmd,
                crate::synth::SynthCommand::TriggerDrum {
                    gm_drum_note: 38,
                    ..
                }
            )),
            "MultiPart playback must emit Snare (38) SynthCommand"
        );
    }

    #[test]
    fn test_natural_end_of_piece_rings_out_while_stop_hard_cuts() {
        let yaml = r#"---
mnx: { version: 1 }
global:
  measures:
    - time: { count: 1, unit: 4 }
      tempos:
        - bpm: 1200
          value: { base: quarter }
parts:
  - name: Guitar
    _x:
      tuning:
        - string: 1
          pitch: { step: E, octave: 4 }
    measures:
      - sequences:
          - content:
              - duration: { base: quarter }
                notes:
                  - id: n1
                    pitch: { step: E, octave: 4 }
                    ties:
                      - target: let_ring_open
                    _x: { string: 1, fret: 0 }
"#;
        let doc: MnxDocument = serde_saphyr::from_str(yaml).unwrap();

        // 1. Live playback track emits DeferredNoteOff for Let Ring at end of track
        let (track, _) = generate_playback_track(&doc, MidiOptions::default());
        assert!(
            track
                .iter()
                .any(|e| matches!(e.kind, PlaybackEventKind::DeferredNoteOff { .. })),
            "Let Ring note at end of piece should emit DeferredNoteOff for live ring-out"
        );
        // SMF export still writes a standard NoteOff so exported .mid files stay valid
        let smf = generate_midi(&doc, MidiOptions::default());
        let smf_note_offs = smf.tracks[0]
            .iter()
            .filter(|ev| {
                matches!(
                    ev.kind,
                    TrackEventKind::Midi {
                        message: MidiMessage::NoteOff { .. },
                        ..
                    }
                )
            })
            .count();
        assert_eq!(smf_note_offs, 1, "SMF export must still emit NoteOff for Let Ring");

        // 2. Natural completion on internal synth does NOT send AllNotesOff -> sound keeps ringing!
        let (engine, mut mixer) = crate::synth::SynthEngine::new_headless(48_000.0, 2);
        let mut player = MidiPlayer::new();
        player.set_synth_routing(Some(engine.sender()), false);

        let cfg = PartMidiConfig {
            part_idx: 0,
            port_index: 0,
            pitch_bend_range: 2,
            string_to_channel: HashMap::new(),
            is_mpe: false,
            is_percussion: false,
            percussion_channel: u4::from(9),
            use_internal_synth: true,
            use_external_midi: false,
            midi_sync_offset_ms: 0,
        };
        player
            .play_multi_part(&doc, vec![cfg], 1200.0, u15::from(480), 0, None)
            .expect("play_multi_part");

        // Wait for the 50ms piece to finish naturally (1 beat at 1200 BPM = 50ms)
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while player.is_playing() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!player.is_playing(), "Playback should have completed naturally");

        // Render audio after piece finished naturally: the ringing string MUST still be audible!
        let mut buf = [0.0_f32; 512];
        let mut peak_after_natural_end = 0.0_f32;
        for _ in 0..8 {
            mixer.process_f32(&mut buf, 2);
            for &s in &buf {
                peak_after_natural_end = peak_after_natural_end.max(s.abs());
            }
        }
        assert!(
            peak_after_natural_end > 0.01 && mixer.active_parts_mask() != 0,
            "Natural end of piece must let internal synth ring out (peak={})",
            peak_after_natural_end
        );

        // 3. Pressing Stop MUST hard-cut the ringing synth sound immediately!
        player.stop();
        mixer.process_f32(&mut buf, 2);
        assert_eq!(
            mixer.active_parts_mask(),
            0,
            "Hitting Stop must hard-cut internal synth voices"
        );
        let peak_after_stop = buf.iter().fold(0.0_f32, |acc, &s| acc.max(s.abs()));
        assert_eq!(peak_after_stop, 0.0, "Audio buffer must be completely silent after Stop");
    }

    #[test]
    fn test_audio_sync_config_persistence_and_clamping() {
        let tmp_path = std::env::temp_dir().join(format!(
            "guitab_audio_sync_test_{}.yaml",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&tmp_path);

        let mut cfg = AudioSyncConfig::default();
        cfg.set_offset_ms_for_port("IAC Driver Bus 1", 25);
        cfg.set_offset_ms_for_port("Hardware Synth", -12);
        cfg.set_offset_ms_for_port("Clamped High", 999);
        cfg.set_offset_ms_for_port("Clamped Low", -999);
        cfg.set_offset_ms_for_port("Zero Port", 0);

        assert_eq!(cfg.offset_ms_for_port("IAC Driver Bus 1"), 25);
        assert_eq!(cfg.offset_ms_for_port("Hardware Synth"), -12);
        assert_eq!(cfg.offset_ms_for_port("Clamped High"), MAX_MIDI_SYNC_OFFSET_MS);
        assert_eq!(cfg.offset_ms_for_port("Clamped Low"), MIN_MIDI_SYNC_OFFSET_MS);
        assert!(!cfg.midi_port_offsets_ms.contains_key("Zero Port"));

        cfg.save_to_path(&tmp_path).expect("save audio sync config");
        let loaded = AudioSyncConfig::load_from_path(&tmp_path);
        let _ = std::fs::remove_file(&tmp_path);

        assert_eq!(loaded, cfg);
        assert_eq!(loaded.offset_ms_for_port("IAC Driver Bus 1"), 25);
        assert_eq!(loaded.offset_ms_for_port("Hardware Synth"), -12);
        assert_eq!(loaded.offset_ms_for_port("Unknown Port"), 0);
    }

    #[test]
    fn test_per_part_routing_and_latency_aligned_schedule() {
        let yaml = r#"---
mnx: { version: 1 }
global:
  measures:
    - time: { count: 1, unit: 4 }
      tempos:
        - bpm: 120
          value: { base: quarter }
parts:
  - name: Synth Guitar
    _x:
      tuning:
        - string: 1
          pitch: { step: E, octave: 4 }
    measures:
      - sequences:
          - content:
              - duration: { base: quarter }
                notes:
                  - id: n1
                    pitch: { step: E, octave: 4 }
                    _x: { string: 1, fret: 0 }
  - name: IAC Lead
    _x:
      tuning:
        - string: 1
          pitch: { step: E, octave: 4 }
    measures:
      - sequences:
          - content:
              - duration: { base: quarter }
                notes:
                  - id: n2
                    pitch: { step: E, octave: 4 }
                    _x: { string: 1, fret: 5 }
  - name: Hardware Pad
    _x:
      tuning:
        - string: 1
          pitch: { step: E, octave: 4 }
    measures:
      - sequences:
          - content:
              - duration: { base: quarter }
                notes:
                  - id: n3
                    pitch: { step: E, octave: 4 }
                    _x: { string: 1, fret: 7 }
"#;
        let doc: MnxDocument = serde_saphyr::from_str(yaml).unwrap();

        // Part 0: Internal Synth only; Part 1: External MIDI on port 0 (+30ms); Part 2: External MIDI on port 1 (+10ms)
        let configs = vec![
            PartMidiConfig {
                part_idx: 0,
                port_index: 0,
                pitch_bend_range: 2,
                string_to_channel: HashMap::new(),
                is_mpe: false,
                is_percussion: false,
                percussion_channel: u4::from(9),
                use_internal_synth: true,
                use_external_midi: false,
                midi_sync_offset_ms: 0,
            },
            PartMidiConfig {
                part_idx: 1,
                port_index: 0,
                pitch_bend_range: 2,
                string_to_channel: HashMap::new(),
                is_mpe: false,
                is_percussion: false,
                percussion_channel: u4::from(9),
                use_internal_synth: false,
                use_external_midi: true,
                midi_sync_offset_ms: 30,
            },
            PartMidiConfig {
                part_idx: 2,
                port_index: 1,
                pitch_bend_range: 2,
                string_to_channel: HashMap::new(),
                is_mpe: false,
                is_percussion: false,
                percussion_channel: u4::from(9),
                use_internal_synth: false,
                use_external_midi: true,
                midi_sync_offset_ms: 10,
            },
        ];

        let (track, ppq) = generate_multi_part_playback_track(
            &doc,
            &configs,
            120.0,
            u15::from(480),
            0,
            None,
        );

        let synth_triggers: Vec<_> = track
            .iter()
            .filter(|e| matches!(e.kind, MultiPartPlaybackEventKind::Synth(crate::synth::SynthCommand::TriggerString { .. })))
            .collect();
        assert_eq!(synth_triggers.len(), 1, "Only Part 0 should emit Synth TriggerString");

        let mut offsets = HashMap::new();
        offsets.insert(0usize, 30i32);
        offsets.insert(1usize, 10i32);
        let schedule = build_latency_aligned_schedule(track, ppq, &offsets);

        let first_port0_note_on = schedule
            .iter()
            .find(|e| matches!(e.kind, MultiPartPlaybackEventKind::Midi { port_index: 0, message: MidiMessage::NoteOn { .. }, .. }))
            .expect("Port 0 NoteOn");
        let first_port1_note_on = schedule
            .iter()
            .find(|e| matches!(e.kind, MultiPartPlaybackEventKind::Midi { port_index: 1, message: MidiMessage::NoteOn { .. }, .. }))
            .expect("Port 1 NoteOn");
        let first_synth_trigger = schedule
            .iter()
            .find(|e| matches!(e.kind, MultiPartPlaybackEventKind::Synth(crate::synth::SynthCommand::TriggerString { .. })))
            .expect("Synth TriggerString");

        // Max latency is +30ms (Port 0):
        // - Port 0 fires at 0 us (arrives at +30ms)
        // - Port 1 (+10ms) fires at +20_000 us (arrives at +30ms)
        // - Internal Synth (0ms) fires at +30_000 us (arrives at +30ms)
        assert_eq!(first_port0_note_on.time_us, 0);
        assert_eq!(first_port1_note_on.time_us, 20_000);
        assert_eq!(first_synth_trigger.time_us, 30_000);

        // Negative offset (-15ms: external MIDI is 15ms earlier than internal synth)
        let neg_configs = vec![PartMidiConfig {
            part_idx: 0,
            port_index: 0,
            pitch_bend_range: 2,
            string_to_channel: HashMap::new(),
            is_mpe: false,
            is_percussion: false,
            percussion_channel: u4::from(9),
            use_internal_synth: true,
            use_external_midi: true,
            midi_sync_offset_ms: -15,
        }];
        let (neg_track, neg_ppq) = generate_multi_part_playback_track(
            &doc,
            &neg_configs,
            120.0,
            u15::from(480),
            0,
            None,
        );
        let mut neg_offsets = HashMap::new();
        neg_offsets.insert(0usize, -15i32);
        let neg_sched = build_latency_aligned_schedule(neg_track, neg_ppq, &neg_offsets);
        let neg_synth = neg_sched
            .iter()
            .find(|e| matches!(e.kind, MultiPartPlaybackEventKind::Synth(crate::synth::SynthCommand::TriggerString { .. })))
            .unwrap();
        let neg_midi = neg_sched
            .iter()
            .find(|e| matches!(e.kind, MultiPartPlaybackEventKind::Midi { port_index: 0, message: MidiMessage::NoteOn { .. }, .. }))
            .unwrap();
        assert_eq!(neg_synth.time_us, 0, "Internal synth fires immediately when external MIDI is ahead");
        assert_eq!(neg_midi.time_us, 15_000, "External MIDI is delayed by 15ms to align with internal synth");
    }
}

pub fn walk_events_with_scaling<'a>(
    content: &'a [crate::mnx::SequenceItem],
    out: &mut Vec<(&'a crate::mnx::Event, f64)>,
    scale: f64,
) {
    for item in content {
        match item {
            crate::mnx::SequenceItem::Event(e) => out.push((e, scale)),
            crate::mnx::SequenceItem::Grace(g) => {
                walk_events_with_scaling(&g.content, out, 0.0);
            }
            crate::mnx::SequenceItem::Tuplet(t) => {
                let inner_beats = crate::validate::duration_to_quarter_beats(&t.inner.duration)
                    * (t.inner.multiple as f64);
                let outer_beats = crate::validate::duration_to_quarter_beats(&t.outer.duration)
                    * (t.outer.multiple as f64);
                let new_scale = if inner_beats > 0.0 {
                    scale * (outer_beats / inner_beats)
                } else {
                    scale
                };
                walk_events_with_scaling(&t.content, out, new_scale);
            }
        }
    }
}
