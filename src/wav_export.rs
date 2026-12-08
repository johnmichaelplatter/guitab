//! Offline `.wav` audio exporter driven by the headless [`SynthMixer`] and multi-part sequencer.
//!
//! Renders all instrument parts in an [`MnxDocument`] with sample-accurate tempo/tick timing,
//! captures natural end-of-piece ring-out tails (cymbals, drums, body resonance, Let Ring),
//! optionally peak-normalizes, and encodes a standard stereo RIFF/WAVE file (`PCM16`, `PCM24`,
//! or `IEEE Float32`) with zero external crate dependencies.

use crate::midi::{generate_multi_part_playback_track, MultiPartPlaybackEventKind, PartMidiConfig};
use crate::mnx::MnxDocument;
use crate::synth::backend::{SynthMixer, MAX_SYNTH_PARTS};
use crate::synth::command::SynthCommand;
use crate::synth::patch::{DrumRole, SynthPreset};
use midly::num::{u15, u4};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WavBitDepth {
    Pcm16,
    Pcm24,
    Float32,
}

impl WavBitDepth {
    pub const ALL: [WavBitDepth; 3] = [
        WavBitDepth::Pcm16,
        WavBitDepth::Pcm24,
        WavBitDepth::Float32,
    ];

    pub const fn bits_per_sample(self) -> u16 {
        match self {
            WavBitDepth::Pcm16 => 16,
            WavBitDepth::Pcm24 => 24,
            WavBitDepth::Float32 => 32,
        }
    }

    pub const fn bytes_per_sample(self) -> usize {
        match self {
            WavBitDepth::Pcm16 => 2,
            WavBitDepth::Pcm24 => 3,
            WavBitDepth::Float32 => 4,
        }
    }

    pub const fn audio_format_tag(self) -> u16 {
        match self {
            WavBitDepth::Pcm16 | WavBitDepth::Pcm24 => 1, // WAVE_FORMAT_PCM
            WavBitDepth::Float32 => 3,                    // WAVE_FORMAT_IEEE_FLOAT
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            WavBitDepth::Pcm16 => "16-bit PCM (Standard)",
            WavBitDepth::Pcm24 => "24-bit PCM (Studio)",
            WavBitDepth::Float32 => "32-bit Float (DAW)",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            WavBitDepth::Pcm16 => "16-bit",
            WavBitDepth::Pcm24 => "24-bit",
            WavBitDepth::Float32 => "32-bit float",
        }
    }
}

pub const SUPPORTED_SAMPLE_RATES: [u32; 3] = [44_100, 48_000, 96_000];

#[derive(Debug, Clone, PartialEq)]
pub struct WavExportOptions {
    pub sample_rate: u32,
    pub bit_depth: WavBitDepth,
    pub default_bpm: f64,
    pub max_tail_seconds: f32,
    pub lead_in_ms: u32,
    pub normalize_peak_db: Option<f32>,
}

impl Default for WavExportOptions {
    fn default() -> Self {
        Self {
            sample_rate: 48_000,
            bit_depth: WavBitDepth::Pcm16,
            default_bpm: 120.0,
            max_tail_seconds: 8.0,
            lead_in_ms: 20,
            normalize_peak_db: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct WavExportSummary {
    pub path: PathBuf,
    pub sample_rate: u32,
    pub bit_depth: WavBitDepth,
    pub num_frames: usize,
    pub duration_secs: f64,
    pub peak_amplitude: f32,
    pub file_size_bytes: usize,
}

fn configure_mixer_for_parts(mixer: &mut SynthMixer, doc: &MnxDocument, part_presets: &[SynthPreset]) {
    let part_count = doc.parts.len().min(MAX_SYNTH_PARTS);
    for p_idx in 0..part_count {
        let preset = part_presets.get(p_idx).cloned().unwrap_or_else(|| {
            if doc.parts[p_idx].is_percussion() {
                SynthPreset::linn_808_kit()
            } else {
                SynthPreset::acoustic_dreadnought()
            }
        });
        let p_u8 = p_idx as u8;
        mixer.dispatch_command(SynthCommand::SetPartEngine {
            part_idx: p_u8,
            engine: preset.engine,
        });
        mixer.dispatch_command(SynthCommand::SetPartProfile {
            part_idx: p_u8,
            profile: preset.body_params.profile_base,
        });
        mixer.dispatch_command(SynthCommand::UpdatePartStringParams {
            part_idx: p_u8,
            params: preset.string_params,
        });
        mixer.dispatch_command(SynthCommand::UpdatePartBodyParams {
            part_idx: p_u8,
            params: preset.body_params,
        });
        mixer.dispatch_command(SynthCommand::UpdatePartFmParams {
            part_idx: p_u8,
            params: preset.fm_params,
        });
        for &role in DrumRole::all() {
            mixer.dispatch_command(SynthCommand::UpdatePartDrumParams {
                part_idx: p_u8,
                drum_role: role,
                params: preset.drum_params.params_for_role(role),
            });
        }
    }
    mixer.dispatch_command(SynthCommand::SetActivePart(0));
}

fn build_all_part_configs(doc: &MnxDocument) -> Vec<PartMidiConfig> {
    doc.parts
        .iter()
        .enumerate()
        .map(|(p_idx, part)| PartMidiConfig {
            part_idx: p_idx,
            port_index: 0,
            pitch_bend_range: 2,
            string_to_channel: HashMap::new(),
            is_mpe: false,
            is_percussion: part.is_percussion(),
            percussion_channel: u4::from(part.percussion_midi_channel().saturating_sub(1).min(15)),
            use_internal_synth: true,
            use_external_midi: false,
            midi_sync_offset_ms: 0,
        })
        .collect()
}

/// Renders all parts of `doc` into interleaved stereo `f32` samples (`[L0, R0, L1, R1, ...]`).
///
/// Progress is reported in permille (`0..=1000`) when `progress_permille` is provided, and
/// rendering aborts cleanly with `Err("WAV export cancelled.".into())` if `cancel_flag` is raised.
pub fn render_score_to_stereo_f32(
    doc: &MnxDocument,
    part_presets: &[SynthPreset],
    opts: &WavExportOptions,
    progress_permille: Option<&AtomicU32>,
    cancel_flag: Option<&AtomicBool>,
) -> Result<(Vec<f32>, f32), String> {
    if doc.parts.is_empty() {
        return Err("No instrument parts available to export.".to_string());
    }
    let sample_rate = opts.sample_rate.max(8_000);
    let sr_f64 = sample_rate as f64;
    let glide_scale = sr_f64 / 48_000.0;

    let part_configs = build_all_part_configs(doc);
    let (track, ppq_f64) = generate_multi_part_playback_track(
        doc,
        &part_configs,
        opts.default_bpm,
        u15::from(480),
        0,
        Some(0),
    );

    let total_ticks: u64 = track.iter().map(|e| e.delta_ticks as u64).sum();

    let (_producer, consumer) = rtrb::RingBuffer::new(4);
    let mut mixer = SynthMixer::new(sample_rate as f32, consumer);
    configure_mixer_for_parts(&mut mixer, doc, part_presets);

    // Estimate capacity upfront to minimize reallocations
    let est_beats = if ppq_f64 > 0.0 {
        total_ticks as f64 / ppq_f64
    } else {
        0.0
    };
    let est_secs = est_beats * (60.0 / opts.default_bpm.max(20.0)) + 2.0;
    let est_frames = ((est_secs * sr_f64).ceil() as usize).min(sample_rate as usize * 600);
    let mut interleaved: Vec<f32> = Vec::with_capacity(est_frames.saturating_mul(2));

    // Short lead-in silence so hardware DACs / media players don't clip beat-0 attack
    let lead_in_frames = ((opts.lead_in_ms as f64 / 1000.0) * sr_f64).round() as usize;
    interleaved.resize(lead_in_frames * 2, 0.0);

    let mut tempo_micros_per_beat = (60_000_000.0 / opts.default_bpm.max(1.0)).max(1.0);
    let mut fractional_samples = 0.0_f64;
    let mut elapsed_ticks = 0_u64;
    let mut frames_since_check = 0_usize;

    for event in track {
        if let Some(cancel) = cancel_flag {
            if cancel.load(Ordering::Relaxed) {
                return Err("WAV export cancelled.".to_string());
            }
        }

        if event.delta_ticks > 0 {
            let samples_per_tick =
                (tempo_micros_per_beat / 1_000_000.0) * sr_f64 / ppq_f64.max(1.0);
            fractional_samples += (event.delta_ticks as f64) * samples_per_tick;
            let frames_to_render = fractional_samples.floor() as usize;
            fractional_samples -= frames_to_render as f64;

            for _ in 0..frames_to_render {
                let (l, r) = mixer.next_stereo_frame();
                interleaved.push(l);
                interleaved.push(r);
                frames_since_check += 1;
                if frames_since_check >= 2048 {
                    frames_since_check = 0;
                    if let Some(cancel) = cancel_flag {
                        if cancel.load(Ordering::Relaxed) {
                            return Err("WAV export cancelled.".to_string());
                        }
                    }
                }
            }

            elapsed_ticks = elapsed_ticks.saturating_add(event.delta_ticks as u64);
            if let Some(prog) = progress_permille {
                if total_ticks > 0 {
                    let p = ((elapsed_ticks * 880) / total_ticks).min(880) as u32;
                    prog.store(p, Ordering::Relaxed);
                }
            }
        }

        match event.kind {
            MultiPartPlaybackEventKind::Tempo(t) => {
                tempo_micros_per_beat = (t as f64).max(1.0);
            }
            MultiPartPlaybackEventKind::Synth(mut cmd) => {
                if sample_rate != 48_000 {
                    if let SynthCommand::SlideString {
                        ref mut glide_samples,
                        ..
                    } = cmd
                    {
                        *glide_samples = ((*glide_samples as f64) * glide_scale).round().max(1.0) as u32;
                    }
                }
                mixer.dispatch_command(cmd);
            }
            MultiPartPlaybackEventKind::Midi { .. }
            | MultiPartPlaybackEventKind::DeferredNoteOff { .. }
            | MultiPartPlaybackEventKind::PartEventMarker { .. }
            | MultiPartPlaybackEventKind::EndOfTrack => {}
        }
    }

    // Natural ring-out tail: keep rendering while voices/cymbals/body resonators are still active,
    // up to `max_tail_seconds` (applying a smooth 25ms cosine fade-out if capped).
    let max_tail_frames = ((opts.max_tail_seconds.max(0.0) as f64) * sr_f64).round() as usize;
    let settle_silence_frames = ((0.025 * sr_f64).round() as usize).max(1);
    let mut tail_frames_rendered = 0_usize;
    let mut consecutive_silent_frames = 0_usize;
    let mut hit_tail_cap = false;

    while tail_frames_rendered < max_tail_frames {
        if tail_frames_rendered % 2048 == 0 {
            if let Some(cancel) = cancel_flag {
                if cancel.load(Ordering::Relaxed) {
                    return Err("WAV export cancelled.".to_string());
                }
            }
            if let Some(prog) = progress_permille {
                if max_tail_frames > 0 {
                    let tail_p = ((tail_frames_rendered as u64 * 80) / max_tail_frames as u64)
                        .min(80) as u32;
                    prog.store(880 + tail_p, Ordering::Relaxed);
                }
            }
        }

        let (l, r) = mixer.next_stereo_frame();
        interleaved.push(l);
        interleaved.push(r);
        tail_frames_rendered += 1;

        if mixer.active_parts_mask() == 0 && l.abs() < 1.0e-5 && r.abs() < 1.0e-5 {
            consecutive_silent_frames += 1;
            if consecutive_silent_frames >= settle_silence_frames {
                break;
            }
        } else {
            consecutive_silent_frames = 0;
        }
    }

    if tail_frames_rendered >= max_tail_frames && mixer.active_parts_mask() != 0 {
        hit_tail_cap = true;
    }

    if hit_tail_cap {
        let fade_frames = ((0.025 * sr_f64).round() as usize).min(interleaved.len() / 2);
        let total_frames = interleaved.len() / 2;
        if fade_frames > 1 && total_frames >= fade_frames {
            let start_frame = total_frames - fade_frames;
            for i in 0..fade_frames {
                let t = (i as f32) / ((fade_frames - 1) as f32);
                let gain = 0.5 * (1.0 + (std::f32::consts::PI * t).cos());
                let idx = (start_frame + i) * 2;
                interleaved[idx] *= gain;
                interleaved[idx + 1] *= gain;
            }
        }
    }

    let mut peak = interleaved
        .iter()
        .fold(0.0_f32, |acc, &s| acc.max(s.abs()));

    if let Some(target_db) = opts.normalize_peak_db {
        if peak > 1.0e-6 {
            let target_linear = 10.0_f32.powf(target_db.clamp(-24.0, 0.0) / 20.0);
            let gain = target_linear / peak;
            for s in &mut interleaved {
                *s = (*s * gain).clamp(-1.0, 1.0);
            }
            peak = target_linear;
        }
    }

    if let Some(prog) = progress_permille {
        prog.store(970, Ordering::Relaxed);
    }

    Ok((interleaved, peak))
}

/// Encodes interleaved stereo `f32` audio (`[-1.0, 1.0]`) into a standard RIFF/WAVE byte buffer.
pub fn encode_wav_bytes(
    interleaved_stereo: &[f32],
    sample_rate: u32,
    bit_depth: WavBitDepth,
) -> Result<Vec<u8>, String> {
    if interleaved_stereo.len() % 2 != 0 {
        return Err("Internal audio buffer is not stereo-aligned.".to_string());
    }
    let channels: u16 = 2;
    let bits_per_sample = bit_depth.bits_per_sample();
    let bytes_per_sample = bit_depth.bytes_per_sample();
    let block_align: u16 = channels * (bytes_per_sample as u16);
    let byte_rate: u32 = sample_rate
        .checked_mul(block_align as u32)
        .ok_or_else(|| "WAV byte rate overflow.".to_string())?;

    let data_bytes_u64 = (interleaved_stereo.len() as u64) * (bytes_per_sample as u64);
    let riff_size_u64 = 36_u64 + data_bytes_u64;
    if riff_size_u64 > u32::MAX as u64 {
        return Err("Rendered WAV exceeds the 4 GiB RIFF/WAVE file size limit.".to_string());
    }
    let data_bytes = data_bytes_u64 as u32;
    let riff_size = riff_size_u64 as u32;

    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    // RIFF header
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    // fmt subchunk (16 bytes)
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16_u32.to_le_bytes());
    out.extend_from_slice(&bit_depth.audio_format_tag().to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits_per_sample.to_le_bytes());
    // data subchunk header
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());

    match bit_depth {
        WavBitDepth::Pcm16 => {
            // Deterministic lightweight LCG for TPDF dithering (+/- 1 LSB triangular PDF)
            let mut rng: u32 = 0x1234_5678;
            let mut next_unit = || -> f32 {
                rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                ((rng >> 8) as f32) * (1.0 / 16_777_216.0)
            };
            for &s in interleaved_stereo {
                let clamped = if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 };
                let dither = next_unit() - next_unit();
                let scaled = (clamped * 32_767.0 + dither).round().clamp(-32_768.0, 32_767.0) as i16;
                out.extend_from_slice(&scaled.to_le_bytes());
            }
        }
        WavBitDepth::Pcm24 => {
            for &s in interleaved_stereo {
                let clamped = if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 };
                let scaled = (clamped * 8_388_607.0)
                    .round()
                    .clamp(-8_388_608.0, 8_388_607.0) as i32;
                let le = scaled.to_le_bytes();
                out.extend_from_slice(&le[..3]);
            }
        }
        WavBitDepth::Float32 => {
            for &s in interleaved_stereo {
                let clamped = if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 };
                out.extend_from_slice(&clamped.to_le_bytes());
            }
        }
    }

    Ok(out)
}

/// Renders all parts of `doc` and writes the resulting `.wav` file atomically to `path`.
pub fn export_score_to_wav(
    doc: &MnxDocument,
    part_presets: &[SynthPreset],
    path: &Path,
    opts: &WavExportOptions,
    progress_permille: Option<&AtomicU32>,
    cancel_flag: Option<&AtomicBool>,
) -> Result<WavExportSummary, String> {
    let (samples, peak) =
        render_score_to_stereo_f32(doc, part_presets, opts, progress_permille, cancel_flag)?;
    if let Some(cancel) = cancel_flag {
        if cancel.load(Ordering::Relaxed) {
            return Err("WAV export cancelled.".to_string());
        }
    }
    let wav_bytes = encode_wav_bytes(&samples, opts.sample_rate.max(8_000), opts.bit_depth)?;
    crate::rebar::atomic_write_file(path, &wav_bytes)
        .map_err(|e| format!("Failed to write WAV file: {}", e))?;

    if let Some(prog) = progress_permille {
        prog.store(1000, Ordering::Relaxed);
    }

    let num_frames = samples.len() / 2;
    let duration_secs = num_frames as f64 / (opts.sample_rate.max(8_000) as f64);
    Ok(WavExportSummary {
        path: path.to_path_buf(),
        sample_rate: opts.sample_rate.max(8_000),
        bit_depth: opts.bit_depth,
        num_frames,
        duration_secs,
        peak_amplitude: peak,
        file_size_bytes: wav_bytes.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wav_header_and_bit_depth_encodings() {
        let samples = vec![0.0_f32, 0.5, -0.5, 1.0, -1.0, 0.25];

        // 16-bit PCM
        let pcm16 = encode_wav_bytes(&samples, 48_000, WavBitDepth::Pcm16).unwrap();
        assert_eq!(&pcm16[0..4], b"RIFF");
        assert_eq!(&pcm16[8..12], b"WAVE");
        assert_eq!(&pcm16[12..16], b"fmt ");
        assert_eq!(u16::from_le_bytes([pcm16[20], pcm16[21]]), 1); // PCM
        assert_eq!(u16::from_le_bytes([pcm16[22], pcm16[23]]), 2); // Stereo
        assert_eq!(u32::from_le_bytes(pcm16[24..28].try_into().unwrap()), 48_000);
        assert_eq!(u16::from_le_bytes([pcm16[34], pcm16[35]]), 16);
        assert_eq!(&pcm16[36..40], b"data");
        assert_eq!(u32::from_le_bytes(pcm16[40..44].try_into().unwrap()), 12);
        assert_eq!(pcm16.len(), 44 + 12);

        // 24-bit PCM
        let pcm24 = encode_wav_bytes(&samples, 44_100, WavBitDepth::Pcm24).unwrap();
        assert_eq!(u16::from_le_bytes([pcm24[20], pcm24[21]]), 1);
        assert_eq!(u32::from_le_bytes(pcm24[24..28].try_into().unwrap()), 44_100);
        assert_eq!(u16::from_le_bytes([pcm24[34], pcm24[35]]), 24);
        assert_eq!(pcm24.len(), 44 + 18);

        // 32-bit IEEE Float
        let f32_wav = encode_wav_bytes(&samples, 96_000, WavBitDepth::Float32).unwrap();
        assert_eq!(u16::from_le_bytes([f32_wav[20], f32_wav[21]]), 3); // IEEE Float
        assert_eq!(u32::from_le_bytes(f32_wav[24..28].try_into().unwrap()), 96_000);
        assert_eq!(u16::from_le_bytes([f32_wav[34], f32_wav[35]]), 32);
        assert_eq!(f32_wav.len(), 44 + 24);
        let decoded_sample1 = f32::from_le_bytes(f32_wav[48..52].try_into().unwrap());
        assert!((decoded_sample1 - 0.5).abs() < 1e-6);
    }

    #[test]
    fn test_wav_export_multipart_pitched_percussion_ring_out_and_normalize() {
        let yaml = r#"---
mnx: { version: 1 }
global:
  measures:
    - time: { count: 2, unit: 4 }
      tempos:
        - bpm: 240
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
                    _x: { string: 1, fret: 0 }
              - duration: { base: quarter }
                notes:
                  - id: n2
                    pitch: { step: G, octave: 4 }
                    ties:
                      - target: let_ring_end
                    _x: { string: 1, fret: 3 }
  - name: Drums
    kit:
      snare_drum:
        name: Snare Drum
        sound: 38
        _x:
          line: 1
          shortName: SD
          defaultSymbol: o
    measures:
      - sequences:
          - content:
              - duration: { base: quarter }
                kitNotes:
                  - kitComponent: snare_drum
              - duration: { base: quarter }
                rest: {}
"#;
        let doc: MnxDocument = serde_saphyr::from_str(yaml).unwrap();
        let presets = vec![
            SynthPreset::acoustic_dreadnought(),
            SynthPreset::linn_808_kit(),
        ];
        let opts = WavExportOptions {
            sample_rate: 48_000,
            bit_depth: WavBitDepth::Pcm16,
            default_bpm: 240.0,
            max_tail_seconds: 3.0,
            lead_in_ms: 10,
            normalize_peak_db: Some(-1.0),
        };
        let progress = AtomicU32::new(0);
        let cancel = AtomicBool::new(false);

        let (samples, peak) =
            render_score_to_stereo_f32(&doc, &presets, &opts, Some(&progress), Some(&cancel))
                .expect("offline render");

        // 2 beats at 240 BPM = 0.5s notated; Let Ring tail must extend past 0.6s
        let duration_secs = (samples.len() / 2) as f64 / 48_000.0;
        assert!(
            duration_secs > 0.6,
            "Expected natural ring-out tail beyond 0.5s score, got {:.3}s",
            duration_secs
        );
        let expected_norm_peak = 10.0_f32.powf(-1.0 / 20.0);
        assert!(
            (peak - expected_norm_peak).abs() < 0.01,
            "Expected normalized peak ~{:.4}, got {:.4}",
            expected_norm_peak,
            peak
        );
        assert!(samples.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
        assert!(progress.load(Ordering::Relaxed) >= 880);

        let wav = encode_wav_bytes(&samples, opts.sample_rate, opts.bit_depth).unwrap();
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(wav.len(), 44 + samples.len() * 2);
    }

    #[test]
    fn test_wav_export_cancellation_aborts_cleanly() {
        let yaml = include_str!("../examples/example.yaml");
        let doc: MnxDocument = serde_saphyr::from_str(yaml).unwrap();
        let cancel = AtomicBool::new(true);
        let res = render_score_to_stereo_f32(
            &doc,
            &[],
            &WavExportOptions::default(),
            None,
            Some(&cancel),
        );
        assert!(res.is_err(), "Pre-cancelled export must abort with error");
    }
}
