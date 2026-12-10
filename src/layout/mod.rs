pub mod display_list;
pub mod sizing;
pub mod breaking;
pub mod justification;

pub use display_list::{DisplayList, DrawItem, DrawKind};
pub use sizing::{compute_measure_metrics, compute_measure_metrics_for_parts, MeasureMetrics};
pub use breaking::{
    break_measures_into_systems, pack_systems_into_pages, pack_systems_into_pages_variable_heights,
    PageLayout, SystemLayout,
};
pub use justification::justify_systems;

use crate::mnx::{MnxDocument, PageMargins};

pub const DEFAULT_LAYOUT_BASE_SPACING: f32 = 16.0;

/// Computes the vertical height allocated to a single part staff for a specific measure range
/// (accounting only for lyrics and above-staff markings actually present in that system).
pub fn compute_part_staff_block_height_for_range(
    part: &crate::mnx::Part,
    measure_range: std::ops::Range<usize>,
) -> f32 {
    let num_strings = part.num_strings();
    let line_spacing = 11.0_f32;
    let staff_height = (num_strings as f32 - 1.0).max(0.0) * line_spacing;

    let end = measure_range.end.min(part.measures.len());
    let start = measure_range.start.min(end);
    let mut max_lyric_lines = 0usize;
    let mut has_above_markings = false;

    for m in &part.measures[start..end] {
        for s in &m.sequences {
            for e in s.events() {
                if let Some(l) = &e.lyrics {
                    let count = l
                        .lines
                        .keys()
                        .filter_map(|k| k.parse::<usize>().ok())
                        .max()
                        .unwrap_or(l.lines.len());
                    max_lyric_lines = max_lyric_lines.max(count);
                }
                if !e.text_markings.is_empty()
                    || e.markings.as_ref().and_then(|mk| mk.accent.as_ref()).is_some()
                {
                    has_above_markings = true;
                }
            }
        }
    }

    let lyrics_extra = (max_lyric_lines as f32) * 14.0_f32;
    let above_extra = if has_above_markings { 12.0_f32 } else { 0.0_f32 };
    if part.is_percussion() {
        if max_lyric_lines == 0 {
            staff_height + 40.0 + above_extra
        } else {
            staff_height + 46.0 + lyrics_extra + above_extra
        }
    } else if max_lyric_lines == 0 {
        staff_height + 48.0 + above_extra
    } else {
        staff_height + 56.0 + lyrics_extra + above_extra
    }
}

/// Computes the vertical height allocated to a single part staff across the whole score (legacy helper).
pub fn compute_part_staff_block_height(part: &crate::mnx::Part) -> f32 {
    compute_part_staff_block_height_for_range(part, 0..part.measures.len())
}

/// Vertical spacing between stacked instrument blocks within a single system.
pub const INTER_PART_SYSTEM_GAP: f32 = 16.0;

/// Computes the complete paginated and justified layout for a document (first part by default).
pub fn compute_score_layout(doc: &MnxDocument, base_spacing: f32) -> Vec<PageLayout> {
    compute_score_layout_for_parts(doc, base_spacing, &[0])
}

/// Computes the complete paginated and justified layout for a specific subset of parts.
pub fn compute_score_layout_for_parts(
    doc: &MnxDocument,
    base_spacing: f32,
    active_parts: &[usize],
) -> Vec<PageLayout> {
    let layout_cfg = doc.layout.as_ref();
    let page_size_str = layout_cfg.map(|l| l.page_size.as_str()).unwrap_or("letter");
    let orientation_str = layout_cfg
        .map(|l| l.orientation.as_str())
        .unwrap_or("portrait");
    let (base_w, base_h) = match page_size_str.to_lowercase().as_str() {
        "a4" => (794.0_f32, 1123.0_f32), // A4 in standard points @ 96DPI approx
        _ => (816.0_f32, 1056.0_f32),    // US Letter @ 96DPI (8.5 x 11 in)
    };
    let (page_w, page_h) = if orientation_str.eq_ignore_ascii_case("landscape") {
        (base_h, base_w)
    } else {
        (base_w, base_h)
    };

    let mut margins = layout_cfg
        .map(|l| l.margins.clone())
        .unwrap_or_else(PageMargins::default);
    if margins.left + margins.right > page_w - 200.0 {
        let max_lr = (page_w - 200.0).max(20.0);
        let scale = max_lr / (margins.left + margins.right).max(1.0);
        margins.left *= scale;
        margins.right *= scale;
    }
    if margins.top + margins.bottom > page_h - 160.0 {
        let max_tb = (page_h - 160.0).max(20.0);
        let scale = max_tb / (margins.top + margins.bottom).max(1.0);
        margins.top *= scale;
        margins.bottom *= scale;
    }
    let justify_last = layout_cfg.map(|l| l.justify_last_system).unwrap_or(false);
    let content_scale = layout_cfg
        .map(|l| l.scale_factor)
        .unwrap_or(1.0)
        .clamp(0.40, 1.50);

    let virt_page_w = page_w / content_scale;
    let virt_page_h = page_h / content_scale;
    let virt_margins = PageMargins {
        top: margins.top / content_scale,
        bottom: margins.bottom / content_scale,
        left: margins.left / content_scale,
        right: margins.right / content_scale,
    };

    let valid_parts: Vec<usize> = active_parts
        .iter()
        .copied()
        .filter(|&idx| idx < doc.parts.len())
        .collect();
    let effective_parts = if valid_parts.is_empty() && !doc.parts.is_empty() {
        vec![0]
    } else {
        valid_parts
    };

    let system_gap = 14.0_f32;
    let first_page_header_height = 75.0_f32;

    let effective_base_spacing = if base_spacing > 0.0 { base_spacing } else { DEFAULT_LAYOUT_BASE_SPACING };
    let metrics = compute_measure_metrics_for_parts(doc, effective_base_spacing, &effective_parts);

    // Reserve left space inside the page margin for open-string / drum-line prefixes and
    // multi-part instrument names (which are rendered right-aligned to the left of the opening barline).
    let mut max_prefix_chars = 0usize;
    let mut max_name_chars = 0usize;
    for &p_idx in &effective_parts {
        let Some(part) = doc.parts.get(p_idx) else {
            continue;
        };
        if part.is_percussion() {
            for pfx in crate::render::get_part_line_prefixes(part) {
                max_prefix_chars = max_prefix_chars.max(pfx.chars().count());
            }
        } else {
            let edo = part.edo();
            let num_s = part.num_strings();
            for s in 1..=num_s {
                let lbl = if let Some(pitch) = part.get_string_tuning(s as u8) {
                    crate::render::format_pitch(&pitch, edo)
                } else {
                    match s {
                        1 => "E",
                        2 => "B",
                        3 => "G",
                        4 => "D",
                        5 => "A",
                        6 => "E",
                        7 => "B",
                        8 => "F#",
                        _ => "",
                    }
                    .to_string()
                };
                max_prefix_chars = max_prefix_chars.max(lbl.chars().count());
            }
        }
        if effective_parts.len() > 1 {
            max_name_chars = max_name_chars.max(part.display_name(p_idx).chars().count());
        }
    }
    let prefix_w = if max_prefix_chars > 0 {
        (max_prefix_chars as f32) * 6.5 + 8.0
    } else {
        0.0
    };
    let name_w = if effective_parts.len() > 1 && max_name_chars > 0 {
        ((max_name_chars as f32) * 6.4 + 10.0).min(150.0)
    } else {
        0.0
    };
    let max_indent = (virt_page_w - virt_margins.left - virt_margins.right - 220.0).max(0.0);
    let system_left_indent = prefix_w.max(name_w).min(max_indent);

    let content_w = (virt_page_w - virt_margins.left - system_left_indent - virt_margins.right).max(200.0);
    let locked_systems = doc.layout.as_ref().map(|l| l.locked_systems.as_slice()).unwrap_or(&[]);
    let system_breaks = break_measures_into_systems(&metrics, content_w, locked_systems);

    let system_heights: Vec<f32> = system_breaks
        .iter()
        .map(|s_break| {
            let mut h = 0.0_f32;
            for (i, &p_idx) in effective_parts.iter().enumerate() {
                if let Some(part) = doc.parts.get(p_idx) {
                    if i > 0 {
                        h += INTER_PART_SYSTEM_GAP;
                    }
                    h += compute_part_staff_block_height_for_range(
                        part,
                        s_break.measure_range.clone(),
                    );
                }
            }
            if h <= 0.0 {
                111.0
            } else {
                h
            }
        })
        .collect();

    let mut pages = pack_systems_into_pages_variable_heights(
        system_breaks,
        virt_page_w,
        virt_page_h,
        &virt_margins,
        &system_heights,
        system_gap,
        first_page_header_height,
    );
    for page in &mut pages {
        page.left_indent = system_left_indent;
        page.content_scale = content_scale;
    }
    justify_systems(&mut pages, &metrics, justify_last);

    pages
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::sizing::MeasureMetrics;
    use crate::mnx::PageMargins;

    fn dummy_metrics(idx: usize, width: f32, beats: f64) -> MeasureMetrics {
        MeasureMetrics {
            measure_idx: idx,
            measure_number: (idx + 1) as u32,
            min_width: width,
            spring_stiffness: beats,
            has_system_break: false,
            has_page_break: false,
            time_signature_width: 0.0,
            has_repeat_start: false,
            has_repeat_end: false,
            ending_numbers: None,
        }
    }

    #[test]
    fn test_system_breaker_auto_flow() {
        // Content width 500.0. 4 measures with min_width 150.0 each.
        // Measure 0,1,2 = 450.0 fits on system 1. Measure 3 wraps to system 2.
        let measures = vec![
            dummy_metrics(0, 150.0, 4.0),
            dummy_metrics(1, 150.0, 4.0),
            dummy_metrics(2, 150.0, 4.0),
            dummy_metrics(3, 150.0, 4.0),
        ];

        let breaks = break_measures_into_systems(&measures, 500.0, &[]);
        assert_eq!(breaks.len(), 2);
        assert_eq!(breaks[0].measure_range, 0..3);
        assert_eq!(breaks[1].measure_range, 3..4);
    }

    #[test]
    fn test_system_breaker_hard_breaks() {
        let mut measures = vec![
            dummy_metrics(0, 100.0, 4.0),
            dummy_metrics(1, 100.0, 4.0),
            dummy_metrics(2, 100.0, 4.0),
            dummy_metrics(3, 100.0, 4.0),
        ];
        measures[1].has_system_break = true;
        measures[2].has_page_break = true;

        let breaks = break_measures_into_systems(&measures, 1000.0, &[]);
        assert_eq!(breaks.len(), 3);
        assert_eq!(breaks[0].measure_range, 0..2);
        assert!(!breaks[0].is_page_break);
        assert_eq!(breaks[1].measure_range, 2..3);
        assert!(breaks[1].is_page_break);
        assert_eq!(breaks[2].measure_range, 3..4);
    }

    #[test]
    fn test_locked_system_spans_and_overrides_intermediate_system_break() {
        let mut measures = vec![
            dummy_metrics(0, 100.0, 4.0),
            dummy_metrics(1, 100.0, 4.0),
            dummy_metrics(2, 100.0, 4.0),
            dummy_metrics(3, 100.0, 4.0),
        ];
        // Measure 1 previously had a system break
        measures[1].has_system_break = true;

        // When locked as system [0, 2], the intermediate system break at measure 1 is overridden
        let breaks = break_measures_into_systems(&measures, 1000.0, &[[0, 2]]);
        assert_eq!(breaks.len(), 2);
        assert_eq!(breaks[0].measure_range, 0..3);
        assert!(!breaks[0].is_page_break);
        assert_eq!(breaks[1].measure_range, 3..4);
    }

    #[test]
    fn test_system_justification_right_margin_alignment() {
        let measures = vec![
            dummy_metrics(0, 150.0, 4.0),
            dummy_metrics(1, 150.0, 4.0),
            dummy_metrics(2, 150.0, 4.0),
        ];

        let page_w = 600.0;
        let margins = PageMargins { top: 40.0, bottom: 40.0, left: 50.0, right: 50.0 };
        let content_w = page_w - margins.left - margins.right; // 500.0

        let breaks = break_measures_into_systems(&measures, content_w, &[]);
        let mut pages = pack_systems_into_pages(breaks, page_w, 800.0, &margins, 100.0, 20.0, 0.0);

        // Justify system 0
        justify_systems(&mut pages, &measures, true);

        let system = &pages[0].systems[0];
        let total_system_width: f32 = system.measure_widths.iter().sum();
        let right_edge = system.measure_x_positions[0] + total_system_width;

        // Right edge must align precisely with page_w - margins.right (550.0)
        assert!((right_edge - (page_w - margins.right)).abs() < 1e-3);
    }

    #[test]
    fn test_element_offset_application() {
        use crate::mnx::Offset2D;
        use eframe::egui::{Pos2, Stroke, Color32};
        use std::collections::BTreeMap;

        let mut list = DisplayList::new();
        list.push(DrawItem {
            id: Some("tempo_1".to_string()),
            kind: DrawKind::Line {
                from: Pos2::new(10.0, 20.0),
                to: Pos2::new(50.0, 20.0),
                stroke: Stroke::new(1.0, Color32::BLACK),
            },
            z_index: 0,
        });

        let mut offsets = BTreeMap::new();
        offsets.insert("tempo_1".to_string(), Offset2D { dx: 15.0, dy: -5.0 });

        list.apply_offsets(&offsets);

        if let DrawKind::Line { from, to, .. } = list.items[0].kind {
            assert_eq!(from, Pos2::new(25.0, 15.0));
            assert_eq!(to, Pos2::new(65.0, 15.0));
        } else {
            panic!("Expected line item");
        }
    }

    #[test]
    fn test_variable_part_block_height_only_reserves_lyrics_on_systems_with_lyrics() {
        let yaml = r#"mnx:
  version: 1
global:
  measures:
    - time: { count: 4, unit: 4 }
    - time: { count: 4, unit: 4 }
parts:
  - name: "Guitar"
    _x:
      tuning:
        - { string: 1, pitch: { step: E, octave: 4 } }
        - { string: 2, pitch: { step: B, octave: 3 } }
        - { string: 3, pitch: { step: G, octave: 3 } }
        - { string: 4, pitch: { step: D, octave: 3 } }
        - { string: 5, pitch: { step: A, octave: 2 } }
        - { string: 6, pitch: { step: E, octave: 2 } }
    measures:
      - sequences:
          - content:
              - duration: { base: whole }
                notes:
                  - { pitch: { step: E, octave: 2 }, _x: { string: 6, fret: 0 } }
      - sequences:
          - content:
              - duration: { base: whole }
                notes:
                  - { pitch: { step: E, octave: 2 }, _x: { string: 6, fret: 0 } }
                lyrics:
                  lines:
                    "1": { text: "la" }
"#;
        let mut doc = serde_saphyr::from_str::<MnxDocument>(yaml).expect("valid yaml");
        let h_no_lyrics = compute_part_staff_block_height_for_range(&doc.parts[0], 0..1);
        let h_with_lyrics = compute_part_staff_block_height_for_range(&doc.parts[0], 1..2);
        assert!(
            h_no_lyrics < h_with_lyrics,
            "Measure range without lyrics ({}) should be shorter than measure range with lyrics ({})",
            h_no_lyrics,
            h_with_lyrics
        );

        let mut layout = crate::mnx::ScoreLayout::default();
        layout.locked_systems.push([0, 0]);
        doc.layout = Some(layout);

        let pages = compute_score_layout_for_parts(&doc, DEFAULT_LAYOUT_BASE_SPACING, &[0]);
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].systems.len(), 2);
        assert!(
            pages[0].systems[0].height < pages[0].systems[1].height,
            "System 0 without lyrics ({}) should be shorter than system 1 with lyrics ({})",
            pages[0].systems[0].height,
            pages[0].systems[1].height
        );
    }

    #[test]
    fn test_layout_scale_factor_yaml_and_pdf_page_size() {
        let yaml_default = r#"mnx:
  version: 1
global:
  measures:
    - time: { count: 4, unit: 4 }
_x:
  layout:
    pageSize: letter
    orientation: portrait
parts:
  - name: "Guitar"
    measures:
      - sequences:
          - content:
              - duration: { base: whole }
                rest: {}
"#;
        let mut doc = serde_saphyr::from_str::<MnxDocument>(yaml_default).expect("parsed default");
        let ser_default = serde_saphyr::to_string(&doc).expect("serialize default");
        assert!(
            !ser_default.contains("scaleFactor"),
            "Default scaleFactor=1.0 should be omitted from YAML:\n{}",
            ser_default
        );

        let default_pages = compute_score_layout_for_parts(&doc, DEFAULT_LAYOUT_BASE_SPACING, &[0]);
        let pdf_default =
            crate::pdf_export::generate_score_pdf_bytes_for_parts(&doc, &default_pages, &[0])
                .expect("Default PDF generation should succeed");

        doc.layout.as_mut().unwrap().scale_factor = 0.75;
        let ser_scaled = serde_saphyr::to_string(&doc).expect("serialize scaled");
        assert!(
            ser_scaled.contains("scaleFactor: 0.75"),
            "Non-default scaleFactor should serialize:\n{}",
            ser_scaled
        );
        let roundtrip = serde_saphyr::from_str::<MnxDocument>(&ser_scaled).expect("roundtrip");
        assert!((roundtrip.layout.as_ref().unwrap().scale_factor - 0.75).abs() < 1e-4);

        let pages = compute_score_layout_for_parts(&roundtrip, DEFAULT_LAYOUT_BASE_SPACING, &[0]);
        assert!(!pages.is_empty());
        assert!((pages[0].content_scale - 0.75).abs() < 1e-4);
        assert!(
            pages[0].width > 1000.0,
            "Virtual page width should expand inversely with content_scale (got {})",
            pages[0].width
        );
        assert!((pages[0].width * pages[0].content_scale - default_pages[0].width).abs() < 1e-2);
        assert!((pages[0].height * pages[0].content_scale - default_pages[0].height).abs() < 1e-2);

        let pdf_bytes =
            crate::pdf_export::generate_score_pdf_bytes_for_parts(&roundtrip, &pages, &[0])
                .expect("PDF generation should succeed");
        let pdf_default_text = String::from_utf8_lossy(&pdf_default);
        let pdf_text = String::from_utf8_lossy(&pdf_bytes);
        assert!(pdf_text.starts_with("%PDF-"));
        let extract_mediabox = |s: &str| -> Option<String> {
            let idx = s.find("/MediaBox")?;
            let rest = &s[idx..];
            let end = rest.find(']')?;
            Some(rest[..=end].to_string())
        };
        assert_eq!(
            extract_mediabox(&pdf_text),
            extract_mediabox(&pdf_default_text),
            "Physical Letter MediaBox should remain identical when scale_factor is 0.75"
        );
    }
}
