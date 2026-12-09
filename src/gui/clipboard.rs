use super::*;
use std::collections::{HashMap, HashSet};

impl MnxEditorApp {
    fn collect_note_ids_in_item(item: &crate::mnx::SequenceItem, ids: &mut HashSet<String>) {
        match item {
            crate::mnx::SequenceItem::Event(ev) => {
                for n in &ev.notes {
                    if let Some(id) = &n.id {
                        ids.insert(id.clone());
                    }
                }
            }
            crate::mnx::SequenceItem::Tuplet(t) => {
                for sub in &t.content {
                    Self::collect_note_ids_in_item(sub, ids);
                }
            }
            crate::mnx::SequenceItem::Grace(g) => {
                for sub in &g.content {
                    Self::collect_note_ids_in_item(sub, ids);
                }
            }
        }
    }

    pub(crate) fn extract_items_for_part_range(
        doc: &crate::mnx::MnxDocument,
        part_idx: usize,
        min_idx: usize,
        max_idx: usize,
    ) -> Option<(
        ClipboardTrackData,
        Option<crate::mnx::TimeSignature>,
        Vec<CopiedMeasureAttrs>,
    )> {
        let part = doc.parts.get(part_idx)?;

        let mut items = Vec::new();
        let mut cur_e = 0;
        let mut captured_ts = None;
        let mut copied_measure_attrs = Vec::new();

        for (m_idx, m) in part.measures.iter().enumerate() {
            let measure_start_e = cur_e;
            for seq in &m.sequences {
                for item in &seq.content {
                    let item_ev_count = item.event_count();
                    if item_ev_count == 0 {
                        continue;
                    }
                    let item_start = cur_e;
                    let item_end = cur_e + item_ev_count - 1;

                    if let crate::mnx::SequenceItem::Grace(g) = item {
                        let mut selected_sub = Vec::new();
                        for (k, sub) in g.content.iter().enumerate() {
                            let sub_idx = cur_e + k;
                            if sub_idx >= min_idx && sub_idx <= max_idx {
                                selected_sub.push(sub.clone());
                            }
                        }
                        if !selected_sub.is_empty() {
                            items.push(crate::mnx::SequenceItem::Grace(crate::mnx::Grace {
                                item_type: g.item_type.clone(),
                                content: selected_sub,
                            }));
                        }
                    } else if item_start <= max_idx && item_end >= min_idx {
                        let is_first = items.is_empty();
                        if is_first && item_start == measure_start_e {
                            if let Some(gm) = doc.global.measures.get(m_idx) {
                                captured_ts = gm.time;
                            }
                        }
                        items.push(item.clone());
                    }

                    cur_e += item_ev_count;
                }
            }

            let measure_end_e = cur_e.saturating_sub(1);
            if cur_e > measure_start_e && min_idx <= measure_start_e && max_idx >= measure_end_e {
                let gm = doc.global.measures.get(m_idx);
                copied_measure_attrs.push(CopiedMeasureAttrs {
                    time: gm.and_then(|g| g.time),
                    repeat_start: gm.and_then(|g| g.repeat_start.clone()),
                    repeat_end: gm.and_then(|g| g.repeat_end.clone()),
                    barline: gm.and_then(|g| g.barline.clone()),
                    ending: gm.and_then(|g| g.ending.clone()),
                });
            }
        }

        if items.is_empty() {
            return None;
        }

        let mut selected_note_ids = HashSet::new();
        for item in &items {
            Self::collect_note_ids_in_item(item, &mut selected_note_ids);
        }

        let mut copied_arpeggios = Vec::new();
        for m in &part.measures {
            if let Some(arps) = &m.arpeggios {
                for arp in arps {
                    if selected_note_ids.contains(&arp.span.start)
                        && selected_note_ids.contains(&arp.span.end)
                    {
                        copied_arpeggios.push(arp.clone());
                    }
                }
            }
        }

        Some((
            ClipboardTrackData {
                source_part_idx: part_idx,
                is_percussion: part.is_percussion(),
                items,
                arpeggios: copied_arpeggios,
            },
            captured_ts,
            copied_measure_attrs,
        ))
    }

    pub fn extract_selected_items(
        &self,
    ) -> Option<(
        Vec<crate::mnx::SequenceItem>,
        Option<crate::mnx::TimeSignature>,
        Vec<crate::mnx::Arpeggio>,
        Vec<CopiedMeasureAttrs>,
    )> {
        let doc = self.parsed_mnx.as_ref()?;
        let ranges = self.selected_part_event_ranges();
        let &(part_idx, min_idx, max_idx) = ranges
            .iter()
            .find(|&&(p, _, _)| p == self.selected_part_idx)
            .or_else(|| ranges.first())?;
        let (track, ts, measure_attrs) =
            Self::extract_items_for_part_range(doc, part_idx, min_idx, max_idx)?;
        Some((track.items, ts, track.arpeggios, measure_attrs))
    }

    pub fn action_copy(&mut self) {
        let Some(doc) = self.parsed_mnx.as_ref() else {
            return;
        };
        let ranges = self.selected_part_event_ranges();
        if ranges.is_empty() {
            return;
        }

        let mut tracks = Vec::with_capacity(ranges.len());
        let mut primary_ts = None;
        let mut primary_measure_attrs = Vec::new();

        for (i, &(p_idx, min_idx, max_idx)) in ranges.iter().enumerate() {
            if let Some((track, ts, m_attrs)) =
                Self::extract_items_for_part_range(doc, p_idx, min_idx, max_idx)
            {
                if i == 0 || (primary_measure_attrs.is_empty() && !m_attrs.is_empty()) {
                    if primary_ts.is_none() {
                        primary_ts = ts;
                    }
                    if primary_measure_attrs.is_empty() {
                        primary_measure_attrs = m_attrs;
                    }
                }
                tracks.push(track);
            }
        }

        if let Some(first_track) = tracks.first().cloned() {
            self.clipboard = Some(ClipboardData {
                items: first_track.items,
                time_signature: primary_ts,
                arpeggios: first_track.arpeggios,
                measure_attrs: primary_measure_attrs,
                tracks,
            });
        }
    }

    fn clear_event_to_rest(
        ev: &mut crate::mnx::Event,
        erased_note_ids: &mut HashSet<String>,
    ) {
        for n in &ev.notes {
            if let Some(id) = &n.id {
                erased_note_ids.insert(id.clone());
            }
        }
        ev.notes.clear();
        ev.kit_notes.clear();
        ev.slurs = None;
        ev.lyrics = None;
        ev.markings = None;
        ev.ext = crate::mnx::EventExt::default();
        ev.rest = Some(crate::mnx::Rest {});
    }

    /// Erases events `min_idx..=max_idx` in `part_idx` to rests (removing grace events in range),
    /// and populates any touched measure that now has zero notes with clean full-measure rests.
    /// Returns `(collapsed_any_measure, post_erase_anchor_event_idx)`.
    pub(crate) fn erase_part_events_to_rests(
        doc: &mut crate::mnx::MnxDocument,
        part_idx: usize,
        min_idx: usize,
        max_idx: usize,
    ) -> Option<(bool, usize)> {
        let measure_count = doc.parts.get(part_idx)?.measures.len();
        if measure_count == 0 {
            return None;
        }

        let mut expected_beats_per_measure = Vec::with_capacity(measure_count);
        for m_idx in 0..measure_count {
            expected_beats_per_measure
                .push(crate::validate::get_time_signature_for_measure(doc, m_idx).expected_quarter_beats());
        }

        let part = doc.parts.get_mut(part_idx)?;
        let mut orig_measure_start_e = Vec::with_capacity(measure_count);
        let mut touched_measures: Vec<usize> = Vec::new();
        let mut erased_note_ids: HashSet<String> = HashSet::new();
        let mut cur_e = 0usize;

        for (m_idx, m) in part.measures.iter_mut().enumerate() {
            orig_measure_start_e.push(cur_e);
            let mut measure_touched = false;

            for seq in &mut m.sequences {
                let mut new_content = Vec::with_capacity(seq.content.len());
                for item in seq.content.drain(..) {
                    let item_ev_count = item.event_count();
                    if item_ev_count == 0 {
                        continue;
                    }
                    let item_start = cur_e;
                    let item_end = cur_e + item_ev_count - 1;

                    if item_start <= max_idx && item_end >= min_idx {
                        measure_touched = true;
                        match item {
                            crate::mnx::SequenceItem::Event(mut ev) => {
                                Self::clear_event_to_rest(&mut ev, &mut erased_note_ids);
                                new_content.push(crate::mnx::SequenceItem::Event(ev));
                            }
                            crate::mnx::SequenceItem::Tuplet(mut t) => {
                                if item_start >= min_idx && item_end <= max_idx {
                                    for sub in &t.content {
                                        Self::collect_note_ids_in_item(sub, &mut erased_note_ids);
                                    }
                                    let outer_beats =
                                        crate::validate::duration_to_quarter_beats(&t.outer.duration)
                                            * (t.outer.multiple as f64);
                                    new_content.extend(crate::yaml_editor::make_rest_items_for_beats(
                                        outer_beats,
                                    ));
                                } else {
                                    for (k, sub_ev) in t.content.iter_mut().enumerate() {
                                        let sub_idx = cur_e + k;
                                        if sub_idx >= min_idx && sub_idx <= max_idx {
                                            if let crate::mnx::SequenceItem::Event(sev) = sub_ev {
                                                Self::clear_event_to_rest(
                                                    sev,
                                                    &mut erased_note_ids,
                                                );
                                            }
                                        }
                                    }
                                    new_content.push(crate::mnx::SequenceItem::Tuplet(t));
                                }
                            }
                            crate::mnx::SequenceItem::Grace(g) => {
                                let mut remaining = Vec::new();
                                for (k, sub_ev) in g.content.into_iter().enumerate() {
                                    let sub_idx = cur_e + k;
                                    if sub_idx < min_idx || sub_idx > max_idx {
                                        remaining.push(sub_ev);
                                    } else {
                                        Self::collect_note_ids_in_item(
                                            &sub_ev,
                                            &mut erased_note_ids,
                                        );
                                    }
                                }
                                if !remaining.is_empty() {
                                    new_content.push(crate::mnx::SequenceItem::Grace(
                                        crate::mnx::Grace {
                                            item_type: g.item_type,
                                            content: remaining,
                                        },
                                    ));
                                }
                            }
                        }
                    } else {
                        new_content.push(item);
                    }
                    cur_e += item_ev_count;
                }
                seq.content = new_content;
            }

            if measure_touched {
                touched_measures.push(m_idx);
                if let Some(arps) = &mut m.arpeggios {
                    arps.retain(|arp| {
                        !erased_note_ids.contains(&arp.span.start)
                            && !erased_note_ids.contains(&arp.span.end)
                    });
                    if arps.is_empty() {
                        m.arpeggios = None;
                    }
                }
            }
        }

        if touched_measures.is_empty() {
            return None;
        }

        let mut collapsed_any = false;
        for &m_idx in &touched_measures {
            let expected_beats = expected_beats_per_measure.get(m_idx).copied().unwrap_or(4.0);
            let m = &mut part.measures[m_idx];
            let has_any_notes = m
                .sequences
                .iter()
                .flat_map(|s| s.events())
                .any(|ev| ev.has_any_notes());
            if !has_any_notes {
                if let Some(seq) = m.sequences.first_mut() {
                    seq.content = crate::yaml_editor::make_rest_items_for_beats(expected_beats);
                }
                m.arpeggios = None;
                m.beams = None;
                collapsed_any = true;
            }
        }

        let first_m = touched_measures[0];
        let events_before_first_m: usize = part.measures[..first_m]
            .iter()
            .map(|m| m.sequences.iter().map(|s| s.event_count()).sum::<usize>())
            .sum();
        let new_first_m_ev_count: usize = part.measures[first_m]
            .sequences
            .iter()
            .map(|s| s.event_count())
            .sum();
        let rel_in_first_m = min_idx.saturating_sub(orig_measure_start_e[first_m]);
        let clamped_rel = if new_first_m_ev_count > 0 {
            rel_in_first_m.min(new_first_m_ev_count - 1)
        } else {
            0
        };
        let post_idx = events_before_first_m + clamped_rel;

        Some((collapsed_any, post_idx))
    }

    pub fn action_delete_overwrite(&mut self) {
        let ranges = self.selected_part_event_ranges();
        if ranges.is_empty() {
            return;
        }
        let Some(mut doc) = self.parsed_mnx.clone() else {
            return;
        };

        self.is_editing_fret = false;
        self.editing_fret_buf.clear();
        self.editing_string = None;

        let active_part = self.selected_part_idx;
        let mut active_post_idx: Option<usize> = None;

        for &(p_idx, min_idx, max_idx) in &ranges {
            if let Some((_, post_idx)) =
                Self::erase_part_events_to_rests(&mut doc, p_idx, min_idx, max_idx)
            {
                if p_idx == active_part || active_post_idx.is_none() {
                    active_post_idx = Some(post_idx);
                }
            }
        }

        self.apply_mutated_doc_and_clean_ties(doc);
        self.selection_anchor = None;
        self.selection_anchor_part = None;
        self.selected_note_idx_in_event = None;
        if let Some(idx) = active_post_idx {
            let total = self.active_part_event_count();
            if total > 0 {
                self.selected_event_idx = Some(idx.min(total - 1));
            }
        }
    }

    pub(crate) fn rebuild_part_with_rebar(
        part: &mut crate::mnx::Part,
        global_measures: &mut Vec<crate::mnx::GlobalMeasure>,
        flat_items: Vec<crate::mnx::SequenceItem>,
        arpeggios_to_add: Vec<crate::mnx::Arpeggio>,
    ) {
        let mut all_arpeggios = Vec::new();
        for m in &part.measures {
            if let Some(arps) = &m.arpeggios {
                all_arpeggios.extend(arps.clone());
            }
        }
        all_arpeggios.extend(arpeggios_to_add);

        part.measures.clear();
        part.measures.push(crate::mnx::Measure {
            comment: None,
            beams: None,
            arpeggios: None,
            sequences: vec![crate::mnx::Sequence {
                comment: None,
                content: flat_items,
            }],
        });
        crate::rebar::rebar_part(part, global_measures);

        let mut note_to_measure = HashMap::new();
        for (m_idx, m) in part.measures.iter().enumerate() {
            fn map_notes(
                items: &[crate::mnx::SequenceItem],
                m_idx: usize,
                map: &mut HashMap<String, usize>,
            ) {
                for item in items {
                    match item {
                        crate::mnx::SequenceItem::Event(ev) => {
                            for n in &ev.notes {
                                if let Some(id) = &n.id {
                                    map.insert(id.clone(), m_idx);
                                }
                            }
                        }
                        crate::mnx::SequenceItem::Tuplet(t) => {
                            map_notes(&t.content, m_idx, map);
                        }
                        crate::mnx::SequenceItem::Grace(g) => {
                            map_notes(&g.content, m_idx, map);
                        }
                    }
                }
            }
            for seq in &m.sequences {
                map_notes(&seq.content, m_idx, &mut note_to_measure);
            }
        }

        for arp in all_arpeggios {
            if let Some(&m_idx) = note_to_measure.get(&arp.span.start) {
                if note_to_measure.contains_key(&arp.span.end) {
                    let m = &mut part.measures[m_idx];
                    if m.arpeggios.is_none() {
                        m.arpeggios = Some(Vec::new());
                    }
                    m.arpeggios.as_mut().unwrap().push(arp);
                }
            }
        }
    }

    pub fn action_cut_overwrite(&mut self) {
        self.action_copy();
        let ranges = self.selected_part_event_ranges();
        if ranges.is_empty() {
            return;
        }
        let Some(mut doc) = self.parsed_mnx.clone() else {
            return;
        };

        self.is_editing_fret = false;
        self.editing_fret_buf.clear();
        self.editing_string = None;

        let active_part = self.selected_part_idx;
        let mut active_post_idx: Option<usize> = None;

        for &(p_idx, min_idx, max_idx) in &ranges {
            if let Some((_, post_idx)) =
                Self::erase_part_events_to_rests(&mut doc, p_idx, min_idx, max_idx)
            {
                if p_idx == active_part || active_post_idx.is_none() {
                    active_post_idx = Some(post_idx);
                }
            }
        }

        self.apply_mutated_doc_and_clean_ties(doc);
        self.selection_anchor = None;
        self.selection_anchor_part = None;
        self.selected_note_idx_in_event = None;
        if let Some(idx) = active_post_idx {
            let total = self.active_part_event_count();
            if total > 0 {
                self.selected_event_idx = Some(idx.min(total - 1));
            }
        }
    }

    fn strip_event_range_from_part(
        part: &crate::mnx::Part,
        min_idx: usize,
        max_idx: usize,
    ) -> Vec<crate::mnx::SequenceItem> {
        let mut flat_items = Vec::new();
        let mut cur_e = 0usize;

        for m in &part.measures {
            for seq in &m.sequences {
                for item in &seq.content {
                    let item_ev_count = item.event_count();
                    if item_ev_count == 0 {
                        continue;
                    }
                    let item_start = cur_e;
                    let item_end = cur_e + item_ev_count - 1;

                    if item_start <= max_idx && item_end >= min_idx {
                        if let crate::mnx::SequenceItem::Grace(g) = item {
                            let mut remaining = Vec::new();
                            for (k, sub) in g.content.iter().enumerate() {
                                let sub_idx = cur_e + k;
                                if sub_idx < min_idx || sub_idx > max_idx {
                                    remaining.push(sub.clone());
                                }
                            }
                            if !remaining.is_empty() {
                                flat_items.push(crate::mnx::SequenceItem::Grace(
                                    crate::mnx::Grace {
                                        item_type: g.item_type.clone(),
                                        content: remaining,
                                    },
                                ));
                            }
                        }
                    } else {
                        flat_items.push(item.clone());
                    }
                    cur_e += item_ev_count;
                }
            }
        }

        flat_items
    }

    pub fn action_cut_time(&mut self) {
        self.action_copy();
        let ranges = self.selected_part_event_ranges();
        if ranges.is_empty() {
            return;
        }
        let Some(mut doc) = self.parsed_mnx.clone() else {
            return;
        };

        self.is_editing_fret = false;
        self.editing_fret_buf.clear();
        self.editing_string = None;

        let all_parts_selected = ranges.len() == doc.parts.len();
        let active_part = self.selected_part_idx;
        let mut active_min_idx = 0usize;

        for &(p_idx, min_idx, max_idx) in &ranges {
            if p_idx == active_part {
                active_min_idx = min_idx;
            }
            let Some(part) = doc.parts.get_mut(p_idx) else {
                continue;
            };
            let mut flat_items = Self::strip_event_range_from_part(part, min_idx, max_idx);
            if flat_items.is_empty() {
                let first_ts_beats = doc
                    .global
                    .measures
                    .first()
                    .and_then(|gm| gm.time)
                    .unwrap_or(crate::mnx::TimeSignature { count: 4, unit: 4 })
                    .expected_quarter_beats();
                flat_items = crate::yaml_editor::make_rest_items_for_beats(first_ts_beats);
            }
            if all_parts_selected {
                Self::rebuild_part_with_rebar(part, &mut doc.global.measures, flat_items, vec![]);
            } else {
                let mut gm_copy = doc.global.measures.clone();
                Self::rebuild_part_with_rebar(part, &mut gm_copy, flat_items, vec![]);
            }
        }

        self.apply_mutated_doc_and_clean_ties(doc);
        let total = self.active_part_event_count();
        self.selected_event_idx = if total > 0 {
            Some(active_min_idx.min(total - 1))
        } else {
            None
        };
        self.selection_anchor = None;
        self.selection_anchor_part = None;
        self.selected_note_idx_in_event = None;
    }

    pub fn prepare_pasted_items(
        items: &mut [crate::mnx::SequenceItem],
        arps: &mut [crate::mnx::Arpeggio],
    ) {
        let mut referenced_ids = std::collections::HashSet::new();

        fn collect_referenced_ids(
            items: &[crate::mnx::SequenceItem],
            referenced_ids: &mut std::collections::HashSet<String>,
        ) {
            for item in items {
                match item {
                    crate::mnx::SequenceItem::Event(ev) => {
                        if let Some(slurs) = &ev.slurs {
                            for s in slurs {
                                referenced_ids.insert(s.target.clone());
                                if let Some(sn) = &s.start_note {
                                    referenced_ids.insert(sn.clone());
                                }
                                if let Some(en) = &s.end_note {
                                    referenced_ids.insert(en.clone());
                                }
                            }
                        }
                        for n in &ev.notes {
                            if let Some(ties) = &n.ties {
                                for t in ties {
                                    referenced_ids.insert(t.target.clone());
                                }
                            }
                            if let Some(h) = &n.ext.harmonic {
                                if let Some(ties) = &h.sounding_note.ties {
                                    for t in ties {
                                        referenced_ids.insert(t.target.clone());
                                    }
                                }
                            }
                        }
                    }
                    crate::mnx::SequenceItem::Tuplet(t) => {
                        collect_referenced_ids(&t.content, referenced_ids);
                    }
                    crate::mnx::SequenceItem::Grace(g) => {
                        collect_referenced_ids(&g.content, referenced_ids);
                    }
                }
            }
        }
        collect_referenced_ids(items, &mut referenced_ids);
        for arp in arps.iter() {
            referenced_ids.insert(arp.span.start.clone());
            referenced_ids.insert(arp.span.end.clone());
        }

        let mut ev_id_map = HashMap::new();
        let mut note_id_map = HashMap::new();
        let mut string_aware_note_remap: HashMap<(String, u8), String> = HashMap::new();

        fn map_ids(
            items: &mut [crate::mnx::SequenceItem],
            referenced_ids: &std::collections::HashSet<String>,
            ev_id_map: &mut HashMap<String, String>,
            note_id_map: &mut HashMap<String, String>,
            string_aware_note_remap: &mut HashMap<(String, u8), String>,
        ) {
            for item in items.iter_mut() {
                match item {
                    crate::mnx::SequenceItem::Event(ev) => {
                        if let Some(old_ev_id) = ev.id.take() {
                            if referenced_ids.contains(&old_ev_id) {
                                let new_ev_id = crate::rebar::generate_event_id();
                                ev_id_map.insert(old_ev_id, new_ev_id.clone());
                                ev.id = Some(new_ev_id);
                            }
                        }

                        for n in ev.notes.iter_mut() {
                            if let Some(old_id) = n.id.take() {
                                if referenced_ids.contains(&old_id) {
                                    let new_note_id = crate::rebar::generate_note_id();
                                    let s = n.string.unwrap_or(0);
                                    note_id_map.insert(old_id.clone(), new_note_id.clone());
                                    string_aware_note_remap
                                        .insert((old_id, s), new_note_id.clone());
                                    n.id = Some(new_note_id);
                                }
                            }
                        }

                        for kn in ev.kit_notes.iter_mut() {
                            if let Some(old_id) = kn.id.take() {
                                if referenced_ids.contains(&old_id) {
                                    let new_id = crate::rebar::generate_note_id();
                                    note_id_map.insert(old_id, new_id.clone());
                                    kn.id = Some(new_id);
                                }
                            }
                        }
                    }
                    crate::mnx::SequenceItem::Tuplet(t) => {
                        map_ids(
                            &mut t.content,
                            referenced_ids,
                            ev_id_map,
                            note_id_map,
                            string_aware_note_remap,
                        );
                    }
                    crate::mnx::SequenceItem::Grace(g) => {
                        map_ids(
                            &mut g.content,
                            referenced_ids,
                            ev_id_map,
                            note_id_map,
                            string_aware_note_remap,
                        );
                    }
                }
            }
        }
        map_ids(
            items,
            &referenced_ids,
            &mut ev_id_map,
            &mut note_id_map,
            &mut string_aware_note_remap,
        );

        fn update_refs(
            items: &mut [crate::mnx::SequenceItem],
            ev_id_map: &HashMap<String, String>,
            note_id_map: &HashMap<String, String>,
            string_aware_note_remap: &HashMap<(String, u8), String>,
        ) {
            for item in items.iter_mut() {
                match item {
                    crate::mnx::SequenceItem::Event(ev) => {
                        if let Some(slurs) = &mut ev.slurs {
                            slurs.retain_mut(|s| {
                                if let Some(new_target) =
                                    ev_id_map.get(&s.target).or_else(|| note_id_map.get(&s.target))
                                {
                                    s.target = new_target.clone();
                                    if let Some(old_start) = &s.start_note {
                                        if let Some(new_start) = note_id_map.get(old_start) {
                                            s.start_note = Some(new_start.clone());
                                        }
                                    }
                                    if let Some(old_end) = &s.end_note {
                                        if let Some(new_end) = note_id_map.get(old_end) {
                                            s.end_note = Some(new_end.clone());
                                        }
                                    }
                                    true
                                } else {
                                    false
                                }
                            });
                            if slurs.is_empty() {
                                ev.slurs = None;
                            }
                        }
                        for n in ev.notes.iter_mut() {
                            let s = n.string.unwrap_or(0);
                            if let Some(ties) = &mut n.ties {
                                ties.retain_mut(|t| {
                                    if let Some(new_target) = string_aware_note_remap
                                        .get(&(t.target.clone(), s))
                                        .or_else(|| note_id_map.get(&t.target))
                                        .or_else(|| ev_id_map.get(&t.target))
                                    {
                                        t.target = new_target.clone();
                                        true
                                    } else {
                                        false
                                    }
                                });
                                if ties.is_empty() {
                                    n.ties = None;
                                }
                            }
                        }
                    }
                    crate::mnx::SequenceItem::Tuplet(t) => {
                        update_refs(&mut t.content, ev_id_map, note_id_map, string_aware_note_remap);
                    }
                    crate::mnx::SequenceItem::Grace(g) => {
                        update_refs(&mut g.content, ev_id_map, note_id_map, string_aware_note_remap);
                    }
                }
            }
        }
        update_refs(items, &ev_id_map, &note_id_map, &string_aware_note_remap);
        for arp in arps {
            if let Some(new_id) = note_id_map.get(&arp.span.start) {
                arp.span.start = new_id.clone();
            }
            if let Some(new_id) = note_id_map.get(&arp.span.end) {
                arp.span.end = new_id.clone();
            }
        }
    }

    fn adapt_items_for_part(
        doc: &crate::mnx::MnxDocument,
        source_part_idx: usize,
        dest_part_idx: usize,
        items: &mut [crate::mnx::SequenceItem],
        arps: &mut Vec<crate::mnx::Arpeggio>,
    ) {
        if source_part_idx == dest_part_idx {
            return;
        }
        let Some(dest_part) = doc.parts.get(dest_part_idx) else {
            return;
        };
        let src_part = doc.parts.get(source_part_idx);
        let dest_is_perc = dest_part.is_percussion();
        let dest_num_strings = dest_part.num_strings().max(1) as u8;
        let ref_note = doc
            .global
            .ext
            .tuning
            .as_ref()
            .and_then(|t| t.reference_note.as_ref());
        let same_pitched_setup = !dest_is_perc
            && src_part.is_some_and(|sp| {
                !sp.is_percussion()
                    && sp.num_strings() == dest_part.num_strings()
                    && sp.edo() == dest_part.edo()
                    && sp.ext.fret_step_multiplier == dest_part.ext.fret_step_multiplier
                    && sp.ext.tuning == dest_part.ext.tuning
                    && sp.ext.custom_frets == dest_part.ext.custom_frets
            });

        if same_pitched_setup {
            return;
        }

        if dest_is_perc {
            arps.clear();
        }

        fn adapt_event(
            ev: &mut crate::mnx::Event,
            src_part: Option<&crate::mnx::Part>,
            dest_part: &crate::mnx::Part,
            dest_is_perc: bool,
            dest_num_strings: u8,
            ref_note: Option<&crate::mnx::ReferenceNoteSpec>,
        ) {
            if dest_is_perc {
                if !ev.notes.is_empty() && ev.kit_notes.is_empty() {
                    let mut new_kns = Vec::new();
                    for n in ev.notes.drain(..) {
                        let line = n.string.unwrap_or(1).clamp(1, dest_num_strings);
                        if let Some((comp_id, _)) = dest_part.kit_component_for_line(line) {
                            let cid = comp_id.to_string();
                            if !new_kns.iter().any(|k: &crate::mnx::KitNote| k.kit_component == cid) {
                                new_kns.push(crate::mnx::KitNote {
                                    kit_component: cid,
                                    id: None,
                                    ext: crate::mnx::KitNoteExt::default(),
                                });
                            }
                        }
                    }
                    ev.kit_notes = new_kns;
                } else if let Some(dest_kit) = &dest_part.kit {
                    let mut remapped = Vec::new();
                    for mut kn in ev.kit_notes.drain(..) {
                        if !dest_kit.contains_key(&kn.kit_component) {
                            let src_line = src_part
                                .and_then(|sp| sp.kit_line_for_component(&kn.kit_component))
                                .unwrap_or(1)
                                .clamp(1, dest_num_strings);
                            if let Some((comp_id, _)) = dest_part.kit_component_for_line(src_line) {
                                kn.kit_component = comp_id.to_string();
                                kn.ext.symbol = None;
                            } else {
                                continue;
                            }
                        }
                        if !remapped
                            .iter()
                            .any(|existing: &crate::mnx::KitNote| existing.kit_component == kn.kit_component)
                        {
                            remapped.push(kn);
                        }
                    }
                    ev.kit_notes = remapped;
                }
                ev.notes.clear();
                ev.slurs = None;
                if ev.kit_notes.is_empty() {
                    ev.rest = Some(crate::mnx::Rest {});
                } else {
                    ev.rest = None;
                }
            } else {
                if !ev.kit_notes.is_empty() && ev.notes.is_empty() {
                    for kn in ev.kit_notes.drain(..) {
                        let line = src_part
                            .and_then(|sp| sp.kit_line_for_component(&kn.kit_component))
                            .unwrap_or(1)
                            .clamp(1, dest_num_strings);
                        if ev.notes.iter().any(|n| n.string == Some(line)) {
                            continue;
                        }
                        if let Some(pitch) =
                            crate::yaml_editor::calculate_pitch_for_string_decimal_fret_with_ref(
                                dest_part, line, 0.0, ref_note,
                            )
                        {
                            let mut note = crate::mnx::Note {
                                id: None,
                                pitch,
                                ..Default::default()
                            };
                            note.string = Some(line);
                            note.fret = Some(0);
                            ev.notes.push(note);
                        }
                    }
                } else {
                    let mut kept = Vec::with_capacity(ev.notes.len());
                    for mut n in ev.notes.drain(..) {
                        let s = n.string.unwrap_or(1);
                        if s < 1 || s > dest_num_strings {
                            continue;
                        }
                        if kept.iter().any(|existing: &crate::mnx::Note| existing.string == Some(s)) {
                            continue;
                        }
                        let dec_fret = n.decimal_fret.unwrap_or_else(|| n.fret.unwrap_or(0) as f64);
                        if let Some(new_pitch) =
                            crate::yaml_editor::calculate_pitch_for_string_decimal_fret_with_ref(
                                dest_part, s, dec_fret, ref_note,
                            )
                        {
                            n.pitch = new_pitch;
                        }
                        n.harmonic = None;
                        kept.push(n);
                    }
                    ev.notes = kept;
                }
                ev.kit_notes.clear();
                if ev.notes.is_empty() {
                    ev.rest = Some(crate::mnx::Rest {});
                } else {
                    ev.rest = None;
                }
            }
        }

        fn walk(
            items: &mut [crate::mnx::SequenceItem],
            src_part: Option<&crate::mnx::Part>,
            dest_part: &crate::mnx::Part,
            dest_is_perc: bool,
            dest_num_strings: u8,
            ref_note: Option<&crate::mnx::ReferenceNoteSpec>,
        ) {
            for item in items {
                match item {
                    crate::mnx::SequenceItem::Event(ev) => {
                        adapt_event(ev, src_part, dest_part, dest_is_perc, dest_num_strings, ref_note);
                    }
                    crate::mnx::SequenceItem::Tuplet(t) => {
                        walk(&mut t.content, src_part, dest_part, dest_is_perc, dest_num_strings, ref_note);
                    }
                    crate::mnx::SequenceItem::Grace(g) => {
                        walk(&mut g.content, src_part, dest_part, dest_is_perc, dest_num_strings, ref_note);
                    }
                }
            }
        }

        walk(items, src_part, dest_part, dest_is_perc, dest_num_strings, ref_note);
    }

    fn event_start_beat_in_part(part: &crate::mnx::Part, target_ev_idx: usize) -> f64 {
        let mut cur_e = 0usize;
        let mut cur_beat = 0.0f64;
        for m in &part.measures {
            let mut measure_beats = 0.0f64;
            for seq in &m.sequences {
                let mut seq_beat = 0.0f64;
                for item in &seq.content {
                    let ev_count = item.event_count();
                    if target_ev_idx >= cur_e && target_ev_idx < cur_e + ev_count {
                        if let crate::mnx::SequenceItem::Tuplet(t) = item {
                            let inner_beats =
                                crate::validate::duration_to_quarter_beats(&t.inner.duration)
                                    * (t.inner.multiple as f64);
                            let outer_beats =
                                crate::validate::duration_to_quarter_beats(&t.outer.duration)
                                    * (t.outer.multiple as f64);
                            let scale = if inner_beats > 0.0 {
                                outer_beats / inner_beats
                            } else {
                                1.0
                            };
                            let mut sub_beat = 0.0;
                            for (k, sub) in t.content.iter().enumerate() {
                                if cur_e + k == target_ev_idx {
                                    return cur_beat + seq_beat + sub_beat;
                                }
                                sub_beat += sub.total_beats() * scale;
                            }
                        }
                        return cur_beat + seq_beat;
                    }
                    cur_e += ev_count;
                    seq_beat += item.total_beats();
                }
                measure_beats = measure_beats.max(seq_beat);
            }
            cur_beat += measure_beats;
        }
        cur_beat
    }

    fn items_event_count(items: &[crate::mnx::SequenceItem]) -> usize {
        items.iter().map(|i| i.event_count()).sum()
    }

    fn items_total_beats(items: &[crate::mnx::SequenceItem]) -> f64 {
        items.iter().map(|i| i.total_beats()).sum()
    }

    fn paste_insert_into_part_at_target(
        doc: &mut crate::mnx::MnxDocument,
        dest_part_idx: usize,
        source_part_idx: usize,
        raw_items: &[crate::mnx::SequenceItem],
        raw_arps: &[crate::mnx::Arpeggio],
        cb_ts: Option<crate::mnx::TimeSignature>,
        has_measure_attrs: bool,
        exact_cursor_ev: Option<usize>,
        dest_beat: f64,
        update_global: bool,
    ) -> Option<(usize, bool, usize)> {
        let mut pasted_items = raw_items.to_vec();
        let mut pasted_arps = raw_arps.to_vec();
        Self::prepare_pasted_items(&mut pasted_items, &mut pasted_arps);
        Self::adapt_items_for_part(
            doc,
            source_part_idx,
            dest_part_idx,
            &mut pasted_items,
            &mut pasted_arps,
        );
        let pasted_ev_count = Self::items_event_count(&pasted_items);

        let part = doc.parts.get(dest_part_idx)?;
        let mut flat_items = Vec::new();
        let mut cur_e = 0usize;
        let mut cur_beat = 0.0f64;
        let mut inserted = false;
        let mut insert_m_idx = 0usize;
        let mut is_measure_start = false;
        let mut inserted_at_ev = 0usize;

        for (m_idx, m) in part.measures.iter().enumerate() {
            let measure_start_e = cur_e;
            let mut measure_beats = 0.0f64;
            for seq in &m.sequences {
                let mut seq_beat = 0.0f64;
                for item in &seq.content {
                    let item_beats = item.total_beats();
                    let item_ev_count = item.event_count();
                    let item_abs_start = cur_beat + seq_beat;
                    let item_abs_end = item_abs_start + item_beats;

                    let trigger_here = if let Some(target_ev) = exact_cursor_ev {
                        cur_e == target_ev
                    } else {
                        !inserted && (item_abs_start >= dest_beat - 1e-4)
                    };

                    if !inserted && trigger_here {
                        insert_m_idx = m_idx;
                        is_measure_start = cur_e == measure_start_e;
                        inserted_at_ev = flat_items.iter().map(|i: &crate::mnx::SequenceItem| i.event_count()).sum();
                        if update_global && is_measure_start && !has_measure_attrs {
                            if let Some(ts) = cb_ts {
                                if let Some(gm) = doc.global.measures.get_mut(m_idx) {
                                    gm.time = Some(ts);
                                }
                            }
                        }
                        flat_items.extend(pasted_items.clone());
                        inserted = true;
                    } else if !inserted
                        && exact_cursor_ev.is_none()
                        && item_abs_start < dest_beat - 1e-4
                        && item_abs_end > dest_beat + 1e-4
                    {
                        if let crate::mnx::SequenceItem::Event(ev) = item {
                            let prefix_beats = dest_beat - item_abs_start;
                            let suffix_beats = item_abs_end - dest_beat;
                            for c in crate::rebar::greedy_split_event_duration(ev.clone(), prefix_beats) {
                                flat_items.push(crate::mnx::SequenceItem::Event(c));
                            }
                            insert_m_idx = m_idx;
                            is_measure_start = false;
                            inserted_at_ev = flat_items.iter().map(|i: &crate::mnx::SequenceItem| i.event_count()).sum();
                            flat_items.extend(pasted_items.clone());
                            for c in crate::rebar::greedy_split_event_duration(ev.clone(), suffix_beats) {
                                flat_items.push(crate::mnx::SequenceItem::Event(c));
                            }
                            inserted = true;
                            cur_e += item_ev_count;
                            seq_beat += item_beats;
                            continue;
                        }
                    }

                    flat_items.push(item.clone());
                    cur_e += item_ev_count;
                    seq_beat += item_beats;
                }
                measure_beats = measure_beats.max(seq_beat);
            }
            cur_beat += measure_beats;
        }

        if !inserted {
            insert_m_idx = part.measures.len();
            is_measure_start = true;
            inserted_at_ev = flat_items.iter().map(|i: &crate::mnx::SequenceItem| i.event_count()).sum();
            flat_items.extend(pasted_items);
        }

        let part_mut = doc.parts.get_mut(dest_part_idx)?;
        if update_global {
            Self::rebuild_part_with_rebar(part_mut, &mut doc.global.measures, flat_items, pasted_arps);
        } else {
            let mut gm_copy = doc.global.measures.clone();
            Self::rebuild_part_with_rebar(part_mut, &mut gm_copy, flat_items, pasted_arps);
        }

        Some((insert_m_idx, is_measure_start, inserted_at_ev.min(inserted_at_ev + pasted_ev_count)))
    }

    pub fn action_paste_insert(&mut self) {
        let Some(cb) = self.clipboard.clone() else {
            return;
        };
        let Some(mut doc) = self.parsed_mnx.clone() else {
            return;
        };

        self.is_editing_fret = false;
        self.editing_fret_buf.clear();
        self.editing_string = None;

        let ranges = self.selected_part_event_ranges();
        let (base_part_idx, ref_part_idx, ref_cursor_ev) = if cb.tracks.len() > 1 && ranges.len() > 1 {
            (ranges[0].0, ranges[0].0, ranges[0].1)
        } else if let Some(c) = self.selected_event_idx {
            let lo = self
                .selected_event_range_for_part(self.selected_part_idx)
                .map(|(l, _)| l)
                .unwrap_or(c);
            let target_ev = if self.selection_anchor.is_some() { lo } else { c };
            (self.selected_part_idx, self.selected_part_idx, target_ev)
        } else if let Some(&(p, lo, _)) = ranges.first() {
            (p, p, lo)
        } else {
            return;
        };

        let Some(ref_part) = doc.parts.get(ref_part_idx) else {
            return;
        };
        let dest_beat = Self::event_start_beat_in_part(ref_part, ref_cursor_ev);

        let effective_tracks = if cb.tracks.is_empty() {
            vec![ClipboardTrackData {
                source_part_idx: base_part_idx,
                is_percussion: false,
                items: cb.items.clone(),
                arpeggios: cb.arpeggios.clone(),
            }]
        } else {
            cb.tracks.clone()
        };

        // Pre-compute where measure_attrs should be inserted in global.measures if present
        if !cb.measure_attrs.is_empty() {
            let mut insert_m_idx = ref_part.measures.len();
            let mut is_measure_start = true;
            let mut cur_e = 0usize;
            'find_m: for (m_idx, m) in ref_part.measures.iter().enumerate() {
                let m_start = cur_e;
                for seq in &m.sequences {
                    for item in &seq.content {
                        if cur_e == ref_cursor_ev {
                            insert_m_idx = m_idx;
                            is_measure_start = cur_e == m_start;
                            break 'find_m;
                        }
                        cur_e += item.event_count();
                    }
                }
            }
            let insert_pos = if is_measure_start {
                insert_m_idx
            } else {
                insert_m_idx + 1
            };
            while doc.global.measures.len() < insert_pos {
                doc.global.measures.push(crate::mnx::GlobalMeasure::default());
            }
            for (i, attrs) in cb.measure_attrs.iter().enumerate() {
                let new_gm = crate::mnx::GlobalMeasure {
                    time: attrs.time,
                    repeat_start: attrs.repeat_start.clone(),
                    repeat_end: attrs.repeat_end.clone(),
                    barline: attrs.barline.clone(),
                    ending: attrs.ending.clone(),
                    ..Default::default()
                };
                doc.global.measures.insert(insert_pos + i, new_gm);
            }
        }

        let mut first_pasted_range: Option<(usize, usize, usize)> = None;
        let mut last_pasted_range: Option<(usize, usize, usize)> = None;

        for (track_offset, track) in effective_tracks.iter().enumerate() {
            let dest_part_idx = base_part_idx + track_offset;
            if dest_part_idx >= doc.parts.len() {
                break;
            }
            let exact_ev = if dest_part_idx == ref_part_idx {
                Some(ref_cursor_ev)
            } else {
                None
            };
            let ev_count = Self::items_event_count(&track.items);
            if Self::paste_insert_into_part_at_target(
                &mut doc,
                dest_part_idx,
                track.source_part_idx,
                &track.items,
                &track.arpeggios,
                cb.time_signature,
                !cb.measure_attrs.is_empty(),
                exact_ev,
                dest_beat,
                track_offset == 0,
            )
            .is_some()
            {
                // Locate pasted range start in dest_part_idx
                let start_ev = if let Some(ev_i) = exact_ev {
                    ev_i.min(doc.parts[dest_part_idx].event_count().saturating_sub(1))
                } else {
                    Self::find_event_at_or_after_beat(&doc.parts[dest_part_idx], dest_beat)
                };
                let end_ev = (start_ev + ev_count.saturating_sub(1))
                    .min(doc.parts[dest_part_idx].event_count().saturating_sub(1));
                if first_pasted_range.is_none() {
                    first_pasted_range = Some((dest_part_idx, start_ev, end_ev));
                }
                last_pasted_range = Some((dest_part_idx, start_ev, end_ev));
            }
        }

        self.apply_mutated_doc_and_clean_ties(doc);

        if let (Some((p0, s0, e0)), Some((p1, _s1, e1))) = (first_pasted_range, last_pasted_range) {
            if p0 == p1 {
                self.selection_anchor = Some(s0);
                self.selection_anchor_part = Some(p0);
                self.selected_event_idx = Some(e0);
            } else {
                self.select_part(p1);
                self.selection_anchor = Some(s0);
                self.selection_anchor_part = Some(p0);
                self.selected_event_idx = Some(e1);
            }
            self.selected_note_idx_in_event = None;
        }
    }

    fn find_event_at_or_after_beat(part: &crate::mnx::Part, target_beat: f64) -> usize {
        let beats = Self::part_event_measure_and_beats(part);
        let mut cur_m = 0usize;
        let mut m_offset = 0.0f64;
        let mut m_max = 0.0f64;
        for (ev_i, &(m_idx, b0, b1)) in beats.iter().enumerate() {
            if m_idx != cur_m {
                m_offset += m_max;
                cur_m = m_idx;
                m_max = 0.0;
            }
            m_max = m_max.max(b1);
            if m_offset + b0 >= target_beat - 1e-3 {
                return ev_i;
            }
        }
        beats.len().saturating_sub(1)
    }

    fn paste_overwrite_into_part_at_target(
        doc: &mut crate::mnx::MnxDocument,
        dest_part_idx: usize,
        source_part_idx: usize,
        raw_items: &[crate::mnx::SequenceItem],
        raw_arps: &[crate::mnx::Arpeggio],
        cb_ts: Option<crate::mnx::TimeSignature>,
        exact_cursor_ev: Option<usize>,
        dest_beat: f64,
        update_global: bool,
    ) -> Option<(usize, usize)> {
        let mut cb_items = raw_items.to_vec();
        let mut pasted_arps = raw_arps.to_vec();
        Self::prepare_pasted_items(&mut cb_items, &mut pasted_arps);
        Self::adapt_items_for_part(
            doc,
            source_part_idx,
            dest_part_idx,
            &mut cb_items,
            &mut pasted_arps,
        );

        let cb_beats = Self::items_total_beats(&cb_items);
        let cb_ev_count = Self::items_event_count(&cb_items);

        let part = doc.parts.get(dest_part_idx)?;
        let mut flat_items: Vec<crate::mnx::SequenceItem> = Vec::new();
        let mut cur_e = 0usize;
        let mut cur_beat = 0.0f64;
        let mut absorbed_beats = 0.0f64;
        let mut inserted = false;
        let mut pasted_start_ev = 0usize;

        for (m_idx, m) in part.measures.iter().enumerate() {
            let measure_start_e = cur_e;
            let mut measure_beats = 0.0f64;
            for seq in &m.sequences {
                let mut seq_beat = 0.0f64;
                for item in &seq.content {
                    let item_beats = item.total_beats();
                    let item_ev_count = item.event_count();
                    let item_abs_start = cur_beat + seq_beat;
                    let item_abs_end = item_abs_start + item_beats;

                    let trigger_here = if let Some(target_ev) = exact_cursor_ev {
                        cur_e == target_ev
                    } else {
                        !inserted && (item_abs_start >= dest_beat - 1e-4)
                    };

                    if !inserted && trigger_here {
                        if update_global && cur_e == measure_start_e {
                            if let Some(ts) = cb_ts {
                                if let Some(gm) = doc.global.measures.get_mut(m_idx) {
                                    gm.time = Some(ts);
                                }
                            }
                        }
                        pasted_start_ev = flat_items.iter().map(|i| i.event_count()).sum();
                        flat_items.extend(cb_items.clone());
                        inserted = true;
                    } else if !inserted
                        && exact_cursor_ev.is_none()
                        && item_abs_start < dest_beat - 1e-4
                        && item_abs_end > dest_beat + 1e-4
                    {
                        if let crate::mnx::SequenceItem::Event(ev) = item {
                            let prefix_beats = dest_beat - item_abs_start;
                            let suffix_beats = item_abs_end - dest_beat;
                            for c in crate::rebar::greedy_split_event_duration(ev.clone(), prefix_beats) {
                                flat_items.push(crate::mnx::SequenceItem::Event(c));
                            }
                            pasted_start_ev = flat_items.iter().map(|i| i.event_count()).sum();
                            flat_items.extend(cb_items.clone());
                            inserted = true;
                            absorbed_beats += suffix_beats;
                            if absorbed_beats > cb_beats + 1e-3 {
                                let excess = absorbed_beats - cb_beats;
                                for c in crate::rebar::greedy_split_event_duration(ev.clone(), excess) {
                                    flat_items.push(crate::mnx::SequenceItem::Event(c));
                                }
                            }
                            cur_e += item_ev_count;
                            seq_beat += item_beats;
                            continue;
                        }
                    }

                    if inserted && absorbed_beats < cb_beats - 1e-3 {
                        absorbed_beats += item_beats;
                        if absorbed_beats > cb_beats + 1e-3 {
                            let excess = absorbed_beats - cb_beats;
                            match item {
                                crate::mnx::SequenceItem::Event(ev) => {
                                    for c in crate::rebar::greedy_split_event_duration(
                                        ev.clone(),
                                        excess,
                                    ) {
                                        flat_items.push(crate::mnx::SequenceItem::Event(c));
                                    }
                                }
                                crate::mnx::SequenceItem::Tuplet(_)
                                | crate::mnx::SequenceItem::Grace(_) => {
                                    flat_items.push(item.clone());
                                }
                            }
                        }
                    } else {
                        flat_items.push(item.clone());
                    }

                    cur_e += item_ev_count;
                    seq_beat += item_beats;
                }
                measure_beats = measure_beats.max(seq_beat);
            }
            cur_beat += measure_beats;
        }

        if !inserted {
            pasted_start_ev = flat_items.iter().map(|i| i.event_count()).sum();
            flat_items.extend(cb_items);
        }

        let part_mut = doc.parts.get_mut(dest_part_idx)?;
        if update_global {
            Self::rebuild_part_with_rebar(part_mut, &mut doc.global.measures, flat_items, pasted_arps);
        } else {
            let mut gm_copy = doc.global.measures.clone();
            Self::rebuild_part_with_rebar(part_mut, &mut gm_copy, flat_items, pasted_arps);
        }

        let new_total = doc.parts[dest_part_idx].event_count();
        let start_clamped = pasted_start_ev.min(new_total.saturating_sub(1));
        let end_clamped = (pasted_start_ev + cb_ev_count.saturating_sub(1))
            .min(new_total.saturating_sub(1));
        Some((start_clamped, end_clamped))
    }

    pub fn action_paste_overwrite(&mut self) {
        let Some(cb) = self.clipboard.clone() else {
            return;
        };
        let Some(mut doc) = self.parsed_mnx.clone() else {
            return;
        };

        self.is_editing_fret = false;
        self.editing_fret_buf.clear();
        self.editing_string = None;

        let ranges = self.selected_part_event_ranges();
        let (base_part_idx, ref_part_idx, ref_cursor_ev) = if cb.tracks.len() > 1 && ranges.len() > 1 {
            (ranges[0].0, ranges[0].0, ranges[0].1)
        } else if let Some(c) = self.selected_event_idx {
            let lo = self
                .selected_event_range_for_part(self.selected_part_idx)
                .map(|(l, _)| l)
                .unwrap_or(c);
            let target_ev = if self.selection_anchor.is_some() { lo } else { c };
            (self.selected_part_idx, self.selected_part_idx, target_ev)
        } else if let Some(&(p, lo, _)) = ranges.first() {
            (p, p, lo)
        } else {
            return;
        };

        let Some(ref_part) = doc.parts.get(ref_part_idx) else {
            return;
        };
        let dest_beat = Self::event_start_beat_in_part(ref_part, ref_cursor_ev);

        let effective_tracks = if cb.tracks.is_empty() {
            vec![ClipboardTrackData {
                source_part_idx: base_part_idx,
                is_percussion: false,
                items: cb.items.clone(),
                arpeggios: cb.arpeggios.clone(),
            }]
        } else {
            cb.tracks.clone()
        };

        let mut first_pasted_range: Option<(usize, usize, usize)> = None;
        let mut last_pasted_range: Option<(usize, usize, usize)> = None;

        for (track_offset, track) in effective_tracks.iter().enumerate() {
            let dest_part_idx = base_part_idx + track_offset;
            if dest_part_idx >= doc.parts.len() {
                break;
            }
            let exact_ev = if dest_part_idx == ref_part_idx {
                Some(ref_cursor_ev)
            } else {
                None
            };
            if let Some((start_ev, end_ev)) = Self::paste_overwrite_into_part_at_target(
                &mut doc,
                dest_part_idx,
                track.source_part_idx,
                &track.items,
                &track.arpeggios,
                cb.time_signature,
                exact_ev,
                dest_beat,
                track_offset == 0,
            ) {
                if first_pasted_range.is_none() {
                    first_pasted_range = Some((dest_part_idx, start_ev, end_ev));
                }
                last_pasted_range = Some((dest_part_idx, start_ev, end_ev));
            }
        }

        self.apply_mutated_doc_and_clean_ties(doc);

        if let (Some((p0, s0, e0)), Some((p1, _s1, e1))) = (first_pasted_range, last_pasted_range) {
            if p0 == p1 {
                self.selection_anchor = Some(s0);
                self.selection_anchor_part = Some(p0);
                self.selected_event_idx = Some(e0);
            } else {
                self.select_part(p1);
                self.selection_anchor = Some(s0);
                self.selection_anchor_part = Some(p0);
                self.selected_event_idx = Some(e1);
            }
            self.selected_note_idx_in_event = None;
        }
    }

    pub fn action_insert_time(&mut self) {
        let cursor = match self.selected_event_idx {
            Some(c) => c,
            None => return,
        };
        let p_idx = self.selected_part_idx;
        let mut doc = match self.parsed_mnx.as_ref() {
            Some(d) => d.clone(),
            None => return,
        };
        let part = match doc.parts.get_mut(p_idx) {
            Some(p) => p,
            None => return,
        };

        let mut flat_items = Vec::new();
        let mut cur_e = 0;
        let mut inserted = false;
        for m in &part.measures {
            for seq in &m.sequences {
                for item in &seq.content {
                    if cur_e == cursor && !inserted {
                        flat_items.push(crate::mnx::SequenceItem::Event(crate::mnx::Event {
                            id: None,
                            duration: crate::mnx::Duration {
                                base: "whole".to_string(),
                                dots: None,
                                multiple: None,
                            },
                            notes: vec![],
                            kit_notes: vec![],
                            rest: Some(crate::mnx::Rest {}),
                            slurs: None,
                            markings: None,
                            lyrics: None,
                            comment: None,
                            ext: crate::mnx::EventExt::default(),
                        }));
                        inserted = true;
                    }
                    flat_items.push(item.clone());
                    cur_e += item.event_count();
                }
            }
        }

        if !inserted {
            flat_items.push(crate::mnx::SequenceItem::Event(crate::mnx::Event {
                id: None,
                duration: crate::mnx::Duration {
                    base: "whole".to_string(),
                    dots: None,
                    multiple: None,
                },
                notes: vec![],
                kit_notes: vec![],
                rest: Some(crate::mnx::Rest {}),
                slurs: None,
                markings: None,
                lyrics: None,
                comment: None,
                ext: crate::mnx::EventExt::default(),
            }));
        }

        Self::rebuild_part_with_rebar(part, &mut doc.global.measures, flat_items, vec![]);

        let cb_count = self
            .clipboard
            .as_ref()
            .map(|cb| Self::items_event_count(&cb.items))
            .unwrap_or(0);
        self.apply_mutated_doc(doc);
        if cb_count > 0 {
            self.selection_anchor = Some(cursor);
            self.selection_anchor_part = Some(p_idx);
            self.selected_event_idx = Some(cursor + cb_count - 1);
        }
    }

    pub fn action_duplicate_overwrite(&mut self) {
        let orig_ranges = self.selected_part_event_ranges();
        if orig_ranges.is_empty() {
            return;
        }
        self.action_copy();
        let &(first_part, _, first_max_ev) = &orig_ranges[0];
        self.select_part(first_part);
        self.selected_event_idx = Some(first_max_ev + 1);
        self.selection_anchor = None;
        self.selection_anchor_part = None;
        self.action_paste_overwrite();
    }

    pub fn action_duplicate_insert(&mut self) {
        let orig_ranges = self.selected_part_event_ranges();
        if orig_ranges.is_empty() {
            return;
        }
        self.action_copy();
        let &(first_part, _, first_max_ev) = &orig_ranges[0];
        self.select_part(first_part);
        self.selected_event_idx = Some(first_max_ev + 1);
        self.selection_anchor = None;
        self.selection_anchor_part = None;
        self.action_paste_insert();
    }
}
