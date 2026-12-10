use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_saphyr::{FlowMap, FlowSeq};

pub mod flow_opt {
    use super::*;
    pub fn serialize<T: Serialize, S: Serializer>(
        val: &Option<T>,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        match val {
            Some(v) => FlowMap(v).serialize(s),
            None => s.serialize_none(),
        }
    }
    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
        d: D,
    ) -> Result<Option<T>, D::Error> {
        Option::<T>::deserialize(d)
    }
}

pub mod flow_req {
    use super::*;
    pub fn serialize<T: Serialize, S: Serializer>(val: &T, s: S) -> Result<S::Ok, S::Error> {
        FlowMap(val).serialize(s)
    }
    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
        d: D,
    ) -> Result<T, D::Error> {
        T::deserialize(d)
    }
}

pub mod flow_seq_req {
    use super::*;
    pub fn serialize<T: Serialize, S: Serializer>(val: &T, s: S) -> Result<S::Ok, S::Error> {
        FlowSeq(val).serialize(s)
    }
    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
        d: D,
    ) -> Result<T, D::Error> {
        T::deserialize(d)
    }
}
use std::fmt;

/// Canonical 15-string standard tuning extended downward in fourths from `E4`..`E2`.
pub const STANDARD_15_STRING_TUNING: [(&str, i32); 15] = [
    ("E", 4),
    ("B", 3),
    ("G", 3),
    ("D", 3),
    ("A", 2),
    ("E", 2),
    ("B", 1),
    ("F#", 1),
    ("C#", 1),
    ("G#", 0),
    ("D#", 0),
    ("A#", 0),
    ("F", 0),
    ("C", 0),
    ("G", 0),
];

#[inline]
pub fn standard_15_string_tuning(string: u8) -> (&'static str, i32) {
    STANDARD_15_STRING_TUNING
        .get(string.saturating_sub(1) as usize)
        .copied()
        .unwrap_or(("G", 0))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AstPath {
    TopLevel(usize, usize, usize),
    InTuplet(usize, usize, usize, usize),
    InGrace(usize, usize, usize, usize),
}

impl AstPath {
    pub fn m_idx(&self) -> usize {
        match self {
            AstPath::TopLevel(m, _, _)
            | AstPath::InTuplet(m, _, _, _)
            | AstPath::InGrace(m, _, _, _) => *m,
        }
    }

    pub fn container_coords(&self) -> (usize, usize, usize) {
        match *self {
            AstPath::TopLevel(m, s, i)
            | AstPath::InTuplet(m, s, i, _)
            | AstPath::InGrace(m, s, i, _) => (m, s, i),
        }
    }
}

impl MnxDocument {
    #[cfg(test)]
    pub fn get_flattened_event_paths(&self) -> Vec<AstPath> {
        self.get_flattened_event_paths_for_part(0)
    }

    pub fn get_flattened_event_paths_for_part(&self, part_idx: usize) -> Vec<AstPath> {
        let mut flattened_events = Vec::new();
        if let Some(part) = self.parts.get(part_idx) {
            for (m_idx, measure) in part.measures.iter().enumerate() {
                for (s_idx, seq) in measure.sequences.iter().enumerate() {
                    for (i_idx, item) in seq.content.iter().enumerate() {
                        match item {
                            crate::mnx::SequenceItem::Event(_) => {
                                flattened_events.push(AstPath::TopLevel(m_idx, s_idx, i_idx));
                            }
                            crate::mnx::SequenceItem::Tuplet(t) => {
                                for (t_idx, inner) in t.content.iter().enumerate() {
                                    if let crate::mnx::SequenceItem::Event(_) = inner {
                                        flattened_events
                                            .push(AstPath::InTuplet(m_idx, s_idx, i_idx, t_idx));
                                    }
                                }
                            }
                            crate::mnx::SequenceItem::Grace(g) => {
                                for (g_idx, inner) in g.content.iter().enumerate() {
                                    if let crate::mnx::SequenceItem::Event(_) = inner {
                                        flattened_events
                                            .push(AstPath::InGrace(m_idx, s_idx, i_idx, g_idx));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        flattened_events
    }

    #[cfg(test)]
    pub fn get_event_at_path(&self, path: AstPath) -> Option<&Event> {
        self.get_event_at_part_path(0, path)
    }

    pub fn get_event_at_part_path(&self, part_idx: usize, path: AstPath) -> Option<&Event> {
        match path {
            AstPath::TopLevel(m, s, i) => {
                if let SequenceItem::Event(e) = self
                    .parts
                    .get(part_idx)?
                    .measures
                    .get(m)?
                    .sequences
                    .get(s)?
                    .content
                    .get(i)?
                {
                    Some(e)
                } else {
                    None
                }
            }
            AstPath::InTuplet(m, s, i, t) => {
                let SequenceItem::Tuplet(tu) = self
                    .parts
                    .get(part_idx)?
                    .measures
                    .get(m)?
                    .sequences
                    .get(s)?
                    .content
                    .get(i)?
                else {
                    return None;
                };
                if let SequenceItem::Event(e) = tu.content.get(t)? {
                    Some(e)
                } else {
                    None
                }
            }
            AstPath::InGrace(m, s, i, g) => {
                let SequenceItem::Grace(gr) = self
                    .parts
                    .get(part_idx)?
                    .measures
                    .get(m)?
                    .sequences
                    .get(s)?
                    .content
                    .get(i)?
                else {
                    return None;
                };
                if let SequenceItem::Event(e) = gr.content.get(g)? {
                    Some(e)
                } else {
                    None
                }
            }
        }
    }

    #[cfg(test)]
    pub fn get_event_mut_at_path(&mut self, path: AstPath) -> Option<&mut Event> {
        self.get_event_mut_at_part_path(0, path)
    }

    pub fn get_event_mut_at_part_path(
        &mut self,
        part_idx: usize,
        path: AstPath,
    ) -> Option<&mut Event> {
        match path {
            AstPath::TopLevel(m, s, i) => {
                if let SequenceItem::Event(e) = self
                    .parts
                    .get_mut(part_idx)?
                    .measures
                    .get_mut(m)?
                    .sequences
                    .get_mut(s)?
                    .content
                    .get_mut(i)?
                {
                    Some(e)
                } else {
                    None
                }
            }
            AstPath::InTuplet(m, s, i, t) => {
                let SequenceItem::Tuplet(tu) = self
                    .parts
                    .get_mut(part_idx)?
                    .measures
                    .get_mut(m)?
                    .sequences
                    .get_mut(s)?
                    .content
                    .get_mut(i)?
                else {
                    return None;
                };
                if let SequenceItem::Event(e) = tu.content.get_mut(t)? {
                    Some(e)
                } else {
                    None
                }
            }
            AstPath::InGrace(m, s, i, g) => {
                let SequenceItem::Grace(gr) = self
                    .parts
                    .get_mut(part_idx)?
                    .measures
                    .get_mut(m)?
                    .sequences
                    .get_mut(s)?
                    .content
                    .get_mut(i)?
                else {
                    return None;
                };
                if let SequenceItem::Event(e) = gr.content.get_mut(g)? {
                    Some(e)
                } else {
                    None
                }
            }
        }
    }
}

impl MnxDocument {
    pub fn score_title(&self) -> Option<&str> {
        self.global.title.as_deref().or_else(|| self.ext.title.as_deref())
    }

    pub fn score_subtitle(&self) -> Option<&str> {
        self.global.subtitle.as_deref().or_else(|| self.ext.subtitle.as_deref())
    }

    pub fn score_composer(&self) -> Option<&str> {
        self.global.composer.as_deref().or_else(|| self.ext.composer.as_deref())
    }

    pub fn clean_dangling_ties(&mut self) {
        let mut all_note_ids = std::collections::HashSet::new();
        let mut all_event_ids = std::collections::HashSet::new();

        for part in &self.parts {
            for ev in part.events() {
                if let Some(eid) = &ev.id {
                    all_event_ids.insert(eid.clone());
                }
                for note in &ev.notes {
                    if let Some(id) = &note.id {
                        all_note_ids.insert(id.clone());
                    }
                }
            }
        }

        for part in &mut self.parts {
            for measure in &mut part.measures {
                for seq in &mut measure.sequences {
                    for ev in seq.events_mut() {
                        for note in &mut ev.notes {
                            if let Some(ties) = &mut note.ties {
                                ties.retain(|tie| {
                                    all_note_ids.contains(&tie.target)
                                        || all_event_ids.contains(&tie.target)
                                });
                                if ties.is_empty() {
                                    note.ties = None;
                                }
                            }
                        }
                    }

                    // Merge adjacent SequenceItem::Grace items
                    let mut i = 0;
                    while i + 1 < seq.content.len() {
                        if matches!(
                            (&seq.content[i], &seq.content[i + 1]),
                            (SequenceItem::Grace(_), SequenceItem::Grace(_))
                        ) {
                            let next_item = seq.content.remove(i + 1);
                            if let (SequenceItem::Grace(g1), SequenceItem::Grace(g2)) =
                                (&mut seq.content[i], next_item)
                            {
                                g1.content.extend(g2.content);
                            }
                        } else {
                            i += 1;
                        }
                    }
                }
            }
        }
    }

    pub fn ensure_unique_ids(&mut self) -> bool {
        let mut changed = false;
        let mut seen_event_ids = std::collections::HashSet::new();
        let mut seen_note_ids = std::collections::HashSet::new();

        let mut event_remap: std::collections::HashMap<String, String> = std::collections::HashMap::new();
        let mut note_remap: std::collections::HashMap<String, String> = std::collections::HashMap::new();
        let mut string_aware_note_remap: std::collections::HashMap<(String, u8), String> = std::collections::HashMap::new();

        // Pass 1: Detect duplicate IDs and collisions between notes and events
        fn inspect_and_fix_ids(
            items: &mut [SequenceItem],
            seen_event_ids: &mut std::collections::HashSet<String>,
            seen_note_ids: &mut std::collections::HashSet<String>,
            event_remap: &mut std::collections::HashMap<String, String>,
            note_remap: &mut std::collections::HashMap<String, String>,
            string_aware_note_remap: &mut std::collections::HashMap<(String, u8), String>,
            changed: &mut bool,
        ) {
            for item in items.iter_mut() {
                match item {
                    SequenceItem::Event(ev) => {
                        if let Some(old_eid) = &ev.id {
                            if seen_event_ids.contains(old_eid) || seen_note_ids.contains(old_eid) {
                                let new_eid = crate::rebar::generate_event_id();
                                event_remap.insert(old_eid.clone(), new_eid.clone());
                                ev.id = Some(new_eid.clone());
                                seen_event_ids.insert(new_eid);
                                *changed = true;
                            } else {
                                seen_event_ids.insert(old_eid.clone());
                            }
                        }

                        for note in &mut ev.notes {
                            if let Some(old_nid) = &note.id {
                                let note_str = note.string.unwrap_or(0);
                                if seen_note_ids.contains(old_nid) || seen_event_ids.contains(old_nid) {
                                    let new_nid = crate::rebar::generate_note_id();
                                    string_aware_note_remap.insert((old_nid.clone(), note_str), new_nid.clone());
                                    if !seen_note_ids.contains(old_nid) {
                                        note_remap.entry(old_nid.clone()).or_insert_with(|| new_nid.clone());
                                    }
                                    note.id = Some(new_nid.clone());
                                    seen_note_ids.insert(new_nid);
                                    *changed = true;
                                } else {
                                    seen_note_ids.insert(old_nid.clone());
                                    string_aware_note_remap.insert((old_nid.clone(), note_str), old_nid.clone());
                                }
                            }
                        }

                        for kn in &mut ev.kit_notes {
                            if let Some(old_kid) = &kn.id {
                                if seen_note_ids.contains(old_kid) || seen_event_ids.contains(old_kid) {
                                    let new_kid = crate::rebar::generate_note_id();
                                    kn.id = Some(new_kid.clone());
                                    seen_note_ids.insert(new_kid);
                                    *changed = true;
                                } else {
                                    seen_note_ids.insert(old_kid.clone());
                                }
                            }
                        }
                    }
                    SequenceItem::Tuplet(t) => {
                        inspect_and_fix_ids(
                            &mut t.content,
                            seen_event_ids,
                            seen_note_ids,
                            event_remap,
                            note_remap,
                            string_aware_note_remap,
                            changed,
                        );
                    }
                    SequenceItem::Grace(g) => {
                        inspect_and_fix_ids(
                            &mut g.content,
                            seen_event_ids,
                            seen_note_ids,
                            event_remap,
                            note_remap,
                            string_aware_note_remap,
                            changed,
                        );
                    }
                }
            }
        }

        for part in &mut self.parts {
            for measure in &mut part.measures {
                for seq in &mut measure.sequences {
                    inspect_and_fix_ids(
                        &mut seq.content,
                        &mut seen_event_ids,
                        &mut seen_note_ids,
                        &mut event_remap,
                        &mut note_remap,
                        &mut string_aware_note_remap,
                        &mut changed,
                    );
                }
            }
        }

        if !changed && event_remap.is_empty() && note_remap.is_empty() {
            return false;
        }

        // Pass 2: Remap ties, slurs, arpeggios
        fn remap_refs(
            items: &mut [SequenceItem],
            event_remap: &std::collections::HashMap<String, String>,
            note_remap: &std::collections::HashMap<String, String>,
            string_aware_note_remap: &std::collections::HashMap<(String, u8), String>,
            changed: &mut bool,
        ) {
            for item in items.iter_mut() {
                match item {
                    SequenceItem::Event(ev) => {
                        if let Some(slurs) = &mut ev.slurs {
                            for slur in slurs.iter_mut() {
                                if let Some(new_t) = event_remap.get(&slur.target) {
                                    slur.target = new_t.clone();
                                    *changed = true;
                                }

                                let slur_str = slur.start_note.as_ref().and_then(|sn| {
                                    ev.notes.iter().find(|n| {
                                        n.id.as_ref() == Some(sn)
                                            || string_aware_note_remap
                                                .get(&(sn.clone(), n.string.unwrap_or(0)))
                                                .map(|mapped| mapped == n.id.as_ref().unwrap_or(&String::new()))
                                                .unwrap_or(false)
                                    }).and_then(|n| n.string)
                                });

                                if let Some(sn) = &slur.start_note {
                                    let mapped_sn = slur_str
                                        .and_then(|st| string_aware_note_remap.get(&(sn.clone(), st)))
                                        .or_else(|| note_remap.get(sn));
                                    if let Some(new_sn) = mapped_sn {
                                        if new_sn != sn {
                                            slur.start_note = Some(new_sn.clone());
                                            *changed = true;
                                        }
                                    }
                                }
                                if let Some(en) = &slur.end_note {
                                    let mapped_en = slur_str
                                        .and_then(|st| string_aware_note_remap.get(&(en.clone(), st)))
                                        .or_else(|| note_remap.get(en));
                                    if let Some(new_en) = mapped_en {
                                        if new_en != en {
                                            slur.end_note = Some(new_en.clone());
                                            *changed = true;
                                        }
                                    }
                                }
                            }
                        }
                        for note in &mut ev.notes {
                            let note_str = note.string.unwrap_or(0);
                            if let Some(ties) = &mut note.ties {
                                for tie in ties.iter_mut() {
                                    if let Some(new_t) = string_aware_note_remap
                                        .get(&(tie.target.clone(), note_str))
                                        .or_else(|| note_remap.get(&tie.target))
                                        .or_else(|| event_remap.get(&tie.target))
                                    {
                                        if new_t != &tie.target {
                                            tie.target = new_t.clone();
                                            *changed = true;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    SequenceItem::Tuplet(t) => {
                        remap_refs(
                            &mut t.content,
                            event_remap,
                            note_remap,
                            string_aware_note_remap,
                            changed,
                        );
                    }
                    SequenceItem::Grace(g) => {
                        remap_refs(
                            &mut g.content,
                            event_remap,
                            note_remap,
                            string_aware_note_remap,
                            changed,
                        );
                    }
                }
            }
        }

        for part in &mut self.parts {
            for measure in &mut part.measures {
                for seq in &mut measure.sequences {
                    remap_refs(
                        &mut seq.content,
                        &event_remap,
                        &note_remap,
                        &string_aware_note_remap,
                        &mut changed,
                    );
                }
                if let Some(arps) = &mut measure.arpeggios {
                    for arp in arps.iter_mut() {
                        if let Some(new_s) = note_remap.get(&arp.span.start) {
                            arp.span.start = new_s.clone();
                            changed = true;
                        }
                        if let Some(new_e) = note_remap.get(&arp.span.end) {
                            arp.span.end = new_e.clone();
                            changed = true;
                        }
                    }
                }
            }
        }

        changed
    }

    pub fn clean_dangling_slides(&mut self) {
        for part in &mut self.parts {
            let mut string_events: std::collections::HashMap<u8, Vec<usize>> =
                std::collections::HashMap::new();
            for (event_idx, ev) in part.events().enumerate() {
                for note in &ev.notes {
                    if let Some(s) = note.string {
                        string_events.entry(s).or_default().push(event_idx);
                    }
                }
            }

            for (ev_i, ev) in part.events_mut().enumerate() {
                for note in &mut ev.notes {
                    if note.slide.is_some() {
                        let has_next = note.string.map_or(false, |s| {
                            string_events
                                .get(&s)
                                .map_or(false, |list| list.iter().any(|&next_ev| next_ev > ev_i))
                        });
                        if !has_next {
                            note.slide = None;
                        }
                    }
                }
            }
        }
    }
}

pub fn deserialize_ext<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum ExtOrVendor<T> {
        Vendor { ursine: T },
        Direct(T),
    }
    Ok(Option::<ExtOrVendor<T>>::deserialize(d)?
        .map(|v| match v {
            ExtOrVendor::Vendor { ursine } => ursine,
            ExtOrVendor::Direct(t) => t,
        })
        .unwrap_or_default())
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct DocumentExt {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub composer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<ScoreLayout>,
}

impl DocumentExt {
    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.subtitle.is_none()
            && self.composer.is_none()
            && self.layout.is_none()
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
pub struct MnxDocument {
    pub mnx: MnxMeta,
    #[serde(rename = "_c", default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(
        rename = "_x",
        default,
        deserialize_with = "deserialize_ext",
        skip_serializing_if = "DocumentExt::is_empty"
    )]
    pub ext: DocumentExt,
    pub global: Global,
    pub parts: Vec<Part>,
}

impl std::ops::Deref for MnxDocument {
    type Target = DocumentExt;
    fn deref(&self) -> &Self::Target {
        &self.ext
    }
}

impl std::ops::DerefMut for MnxDocument {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.ext
    }
}

fn default_page_size() -> String {
    "letter".to_string()
}
fn default_page_orientation() -> String {
    "portrait".to_string()
}
fn is_portrait_orientation(s: &String) -> bool {
    s.eq_ignore_ascii_case("portrait") || s.is_empty()
}
fn default_margin_top_bottom() -> f32 {
    40.0
}
fn default_margin_left_right() -> f32 {
    45.0
}
fn default_measure_numbers() -> String {
    "systemStart".to_string()
}
fn default_false() -> bool {
    false
}
fn default_layout_scale_factor() -> f32 {
    1.0
}
fn is_default_layout_scale_factor(v: &f32) -> bool {
    (*v - 1.0).abs() < 1e-4
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
pub struct ScoreLayout {
    #[serde(default = "default_page_size", rename = "pageSize")]
    pub page_size: String,
    #[serde(
        default = "default_page_orientation",
        skip_serializing_if = "is_portrait_orientation"
    )]
    pub orientation: String,
    #[serde(default)]
    pub margins: PageMargins,
    #[serde(default = "default_measure_numbers", rename = "measureNumbers")]
    pub measure_numbers: String,
    #[serde(
        default = "default_layout_scale_factor",
        skip_serializing_if = "is_default_layout_scale_factor",
        rename = "scaleFactor"
    )]
    pub scale_factor: f32,
    #[serde(default = "default_false", rename = "justifyLastSystem")]
    pub justify_last_system: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub composer: Option<String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub offsets: std::collections::BTreeMap<String, Offset2D>,
    #[serde(default, skip_serializing_if = "Vec::is_empty", rename = "lockedSystems")]
    pub locked_systems: Vec<[usize; 2]>,
}

impl Default for ScoreLayout {
    fn default() -> Self {
        Self {
            page_size: default_page_size(),
            orientation: default_page_orientation(),
            margins: PageMargins::default(),
            measure_numbers: default_measure_numbers(),
            scale_factor: default_layout_scale_factor(),
            justify_last_system: false,
            title: None,
            subtitle: None,
            composer: None,
            offsets: std::collections::BTreeMap::new(),
            locked_systems: Vec::new(),
        }
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
pub struct PageMargins {
    #[serde(default = "default_margin_top_bottom")]
    pub top: f32,
    #[serde(default = "default_margin_top_bottom")]
    pub bottom: f32,
    #[serde(default = "default_margin_left_right")]
    pub left: f32,
    #[serde(default = "default_margin_left_right")]
    pub right: f32,
}

impl Default for PageMargins {
    fn default() -> Self {
        Self {
            top: default_margin_top_bottom(),
            bottom: default_margin_top_bottom(),
            left: default_margin_left_right(),
            right: default_margin_left_right(),
        }
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, Copy, PartialEq)]
pub struct Offset2D {
    pub dx: f32,
    pub dy: f32,
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
pub struct MnxMeta {
    pub version: u32,
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
pub struct ReferenceNoteSpec {
    #[serde(with = "flow_req")]
    pub pitch: Pitch,
    #[serde(rename = "frequencyHz", alias = "frequency_hz")]
    pub frequency_hz: f64,
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct GlobalTuningExt {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "referenceNote"
    )]
    pub reference_note: Option<ReferenceNoteSpec>,
}

impl GlobalTuningExt {
    pub fn is_empty(&self) -> bool {
        self.reference_note.is_none()
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct GlobalExt {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub composer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tuning: Option<GlobalTuningExt>,
}

impl GlobalExt {
    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.subtitle.is_none()
            && self.composer.is_none()
            && self.tuning.as_ref().map(|t| t.is_empty()).unwrap_or(true)
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, Default, PartialEq)]
pub struct Global {
    #[serde(rename = "_c", default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(
        rename = "_x",
        default,
        deserialize_with = "deserialize_ext",
        skip_serializing_if = "GlobalExt::is_empty"
    )]
    pub ext: GlobalExt,
    #[serde(default)]
    pub measures: Vec<GlobalMeasure>,
}

impl std::ops::Deref for Global {
    type Target = GlobalExt;
    fn deref(&self) -> &Self::Target {
        &self.ext
    }
}

impl std::ops::DerefMut for Global {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.ext
    }
}

fn default_repeat_times() -> u32 {
    2
}

fn default_ending_duration() -> u32 {
    1
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
pub struct Ending {
    #[serde(default = "default_ending_duration")]
    pub duration: u32,
    #[serde(with = "flow_seq_req")]
    pub numbers: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<bool>,
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct GlobalMeasureExt {
    #[serde(default, skip_serializing_if = "Vec::is_empty", rename = "tempoChange")]
    pub tempo_changes: Vec<TempoChange>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "systemBreak"
    )]
    pub system_break: Option<bool>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "pageBreak"
    )]
    pub page_break: Option<bool>,
}

impl GlobalMeasureExt {
    pub fn is_empty(&self) -> bool {
        self.tempo_changes.is_empty()
            && self.system_break.is_none()
            && self.page_break.is_none()
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct GlobalMeasure {
    #[serde(default, skip_serializing_if = "Option::is_none", with = "flow_opt")]
    pub time: Option<TimeSignature>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "repeatStart"
    )]
    pub repeat_start: Option<RepeatStart>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "repeatEnd"
    )]
    pub repeat_end: Option<RepeatEnd>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub barline: Option<Barline>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "flow_opt")]
    pub ending: Option<Ending>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tempos: Vec<Tempo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<u32>,
    #[serde(rename = "_c", default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(
        rename = "_x",
        default,
        deserialize_with = "deserialize_ext",
        skip_serializing_if = "GlobalMeasureExt::is_empty"
    )]
    pub ext: GlobalMeasureExt,
}

impl std::ops::Deref for GlobalMeasure {
    type Target = GlobalMeasureExt;
    fn deref(&self) -> &Self::Target {
        &self.ext
    }
}

impl std::ops::DerefMut for GlobalMeasure {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.ext
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
pub struct RepeatStart {}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
pub struct RepeatEnd {
    #[serde(default = "default_repeat_times")]
    pub times: u32,
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
pub struct Barline {
    #[serde(rename = "type")]
    pub barline_type: String,
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
pub struct TempoChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bend: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
pub struct Tempo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub bpm: f64,
    #[serde(with = "flow_req")]
    pub value: Duration,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "flow_opt")]
    pub location: Option<Position>,
}

#[derive(Debug, Deserialize, Serialize, Clone, Copy, PartialEq, Eq)]
pub struct TimeSignature {
    pub count: u32,
    pub unit: u32,
}

impl TimeSignature {
    /// Expected measure capacity in quarter-note beats (e.g. 4/4 -> 4.0, 6/8 -> 3.0, 7/16 -> 1.75).
    #[inline]
    pub fn expected_quarter_beats(&self) -> f64 {
        if self.unit == 0 {
            4.0
        } else {
            (self.count as f64) * (4.0 / (self.unit as f64))
        }
    }
}

/// Typed MNX base rhythmic note values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NoteValue {
    SixtyFourth,
    ThirtySecond,
    Sixteenth,
    Eighth,
    Quarter,
    Half,
    Whole,
    Breve,
}

impl NoteValue {
    /// Ordered duration values used when nudging/cycling note durations in the editor (`[` / `]` or `Shift+Alt+Up/Down`).
    pub const EDITOR_CYCLE: [NoteValue; 7] = [
        NoteValue::SixtyFourth,
        NoteValue::ThirtySecond,
        NoteValue::Sixteenth,
        NoteValue::Eighth,
        NoteValue::Quarter,
        NoteValue::Half,
        NoteValue::Whole,
    ];

    pub fn from_base_str(base_str: &str) -> Option<Self> {
        let s = base_str.trim().to_lowercase();
        if s.contains("breve") || s.contains("double-whole") {
            Some(Self::Breve)
        } else if s.contains("whole") || s == "1" {
            Some(Self::Whole)
        } else if s.contains("half") || s == "1/2" {
            Some(Self::Half)
        } else if s.contains("32nd")
            || s.contains("thirtysecond")
            || s.contains("thirty-second")
            || s == "1/32"
        {
            Some(Self::ThirtySecond)
        } else if s.contains("64th")
            || s.contains("sixtyfourth")
            || s.contains("sixty-fourth")
            || s == "1/64"
        {
            Some(Self::SixtyFourth)
        } else if s.contains("16th") || s.contains("sixteenth") || s == "1/16" {
            Some(Self::Sixteenth)
        } else if s.contains("eighth") || s.contains("8th") || s == "1/8" {
            Some(Self::Eighth)
        } else if s.contains("quarter") || s.contains("4th") || s == "1/4" {
            Some(Self::Quarter)
        } else {
            None
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SixtyFourth => "64th",
            Self::ThirtySecond => "32nd",
            Self::Sixteenth => "16th",
            Self::Eighth => "eighth",
            Self::Quarter => "quarter",
            Self::Half => "half",
            Self::Whole => "whole",
            Self::Breve => "breve",
        }
    }

    pub const fn quarter_beats(self) -> f64 {
        match self {
            Self::SixtyFourth => 0.0625,
            Self::ThirtySecond => 0.125,
            Self::Sixteenth => 0.25,
            Self::Eighth => 0.5,
            Self::Quarter => 1.0,
            Self::Half => 2.0,
            Self::Whole => 4.0,
            Self::Breve => 8.0,
        }
    }

    /// Steps up (`+1`) or down (`-1`) within [`Self::EDITOR_CYCLE`], clamping at `64th`..`whole`.
    pub fn nudged_in_editor_cycle(self, step: i32) -> Self {
        let cur_idx = Self::EDITOR_CYCLE
            .iter()
            .position(|&v| v == self)
            .unwrap_or(match self {
                Self::SixtyFourth => 0,
                Self::Breve => Self::EDITOR_CYCLE.len() - 1,
                _ => 4,
            });
        let new_idx =
            (cur_idx as i32 + step).clamp(0, (Self::EDITOR_CYCLE.len() - 1) as i32) as usize;
        Self::EDITOR_CYCLE[new_idx]
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct KitComponentExt {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u8>,
    #[serde(
        rename = "shortName",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub short_name: Option<String>,
    #[serde(
        rename = "defaultSymbol",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub default_symbol: Option<String>,
    #[serde(
        rename = "symbolSounds",
        default,
        with = "ordered_symbol_sounds",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub symbol_sounds: Vec<(String, u8)>,
}

pub mod ordered_symbol_sounds {
    use serde::de::{MapAccess, SeqAccess, Visitor};
    use serde::ser::SerializeMap;
    use serde::{Deserialize, Deserializer, Serializer};
    use std::fmt;

    pub fn serialize<S: Serializer>(val: &[(String, u8)], s: S) -> Result<S::Ok, S::Error> {
        let mut map = s.serialize_map(Some(val.len()))?;
        for (k, v) in val {
            map.serialize_entry(k, v)?;
        }
        map.end()
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(String, u8)>, D::Error> {
        struct OrderedMapVisitor;
        impl<'de> Visitor<'de> for OrderedMapVisitor {
            type Value = Vec<(String, u8)>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a map or sequence of tab letter mappings to MIDI note numbers")
            }

            fn visit_map<M>(self, mut access: M) -> Result<Self::Value, M::Error>
            where
                M: MapAccess<'de>,
            {
                let mut entries = Vec::with_capacity(access.size_hint().unwrap_or(0));
                while let Some((key, value)) = access.next_entry::<String, u8>()? {
                    if let Some(existing) = entries.iter_mut().find(|(k, _): &&mut (String, u8)| *k == key) {
                        existing.1 = value;
                    } else {
                        entries.push((key, value));
                    }
                }
                Ok(entries)
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                #[derive(Deserialize)]
                struct Pair(String, u8);
                let mut entries = Vec::with_capacity(seq.size_hint().unwrap_or(0));
                while let Some(Pair(k, v)) = seq.next_element()? {
                    entries.push((k, v));
                }
                Ok(entries)
            }
        }
        d.deserialize_any(OrderedMapVisitor)
    }
}

impl KitComponentExt {
    pub fn is_empty(&self) -> bool {
        self.line.is_none()
            && self.short_name.is_none()
            && self.default_symbol.is_none()
            && self.symbol_sounds.is_empty()
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct KitComponent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(
        rename = "staffPosition",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub staff_position: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<u8>,
    #[serde(
        rename = "_x",
        default,
        deserialize_with = "deserialize_ext",
        skip_serializing_if = "KitComponentExt::is_empty"
    )]
    pub ext: KitComponentExt,
}

impl std::ops::Deref for KitComponent {
    type Target = KitComponentExt;
    fn deref(&self) -> &Self::Target {
        &self.ext
    }
}

impl std::ops::DerefMut for KitComponent {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.ext
    }
}

impl KitComponent {
    pub fn effective_default_symbol(&self) -> &str {
        self.ext
            .default_symbol
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("o")
    }

    /// Returns the ordered list of valid tab symbols for this component:
    /// index 0 is `effective_default_symbol()`, followed by each distinct symbol
    /// in `ext.symbol_sounds` in the order listed in setup.
    pub fn ordered_tab_symbols(&self) -> Vec<String> {
        let def = self.effective_default_symbol().to_string();
        let mut out = vec![def];
        for (sym, _) in &self.ext.symbol_sounds {
            let trimmed = sym.trim();
            if !trimmed.is_empty() && !out.iter().any(|s| s == trimmed) {
                out.push(trimmed.to_string());
            }
        }
        out
    }

    pub fn resolve_midi_sound(&self, symbol: Option<&str>) -> u8 {
        if let Some(sym) = symbol {
            let trimmed = sym.trim();
            if let Some((_, note)) = self.ext.symbol_sounds.iter().find(|(k, _)| k == trimmed) {
                return *note;
            }
            let lower = trimmed.to_lowercase();
            if let Some((_, note)) = self.ext.symbol_sounds.iter().find(|(k, _)| k == &lower) {
                return *note;
            }
        }
        self.sound.unwrap_or(38)
    }
}

#[derive(Debug, Deserialize, Clone, PartialEq, Default)]
pub struct PartExt {
    #[serde(
        rename = "microFretDivisions",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub micro_fret_divisions: Option<u8>,
    #[serde(
        rename = "fretStepMultiplier",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub fret_step_multiplier: Option<u8>,
    #[serde(
        rename = "pitchBendRange",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub pitch_bend_range: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capo: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tuning: Option<Vec<StringTuning>>,
    #[serde(
        rename = "customFrets",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub custom_frets: Option<Vec<crate::fretboard_editor::CustomFret>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mpe: Option<bool>,
    #[serde(
        rename = "midiChannel",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub midi_channel: Option<u8>,
    #[serde(
        rename = "internalSynth",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub internal_synth: Option<bool>,
    #[serde(
        rename = "externalMidi",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub external_midi: Option<bool>,
    #[serde(
        rename = "synthPreset",
        alias = "synth_preset",
        default,
        deserialize_with = "deserialize_part_synth_preset"
    )]
    pub synth_preset: Option<crate::synth::SynthPreset>,
    #[serde(skip)]
    pub is_percussion_part: bool,
}

fn deserialize_part_synth_preset<'de, D: Deserializer<'de>>(
    d: D,
) -> Result<Option<crate::synth::SynthPreset>, D::Error> {
    let opt = Option::<crate::synth::patch::compact_yaml::CompactSynthPreset>::deserialize(d)?;
    Ok(opt.map(|c| c.into_preset()))
}

impl Serialize for PartExt {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;

        let is_perc = self.is_percussion_part
            || (self.midi_channel == Some(10)
                && self.tuning.is_none()
                && self.micro_fret_divisions.is_none()
                && self.custom_frets.is_none());

        let mut map = serializer.serialize_map(None)?;
        if let Some(v) = &self.micro_fret_divisions {
            map.serialize_entry("microFretDivisions", v)?;
        }
        if let Some(v) = &self.fret_step_multiplier {
            map.serialize_entry("fretStepMultiplier", v)?;
        }
        if let Some(v) = &self.pitch_bend_range {
            map.serialize_entry("pitchBendRange", v)?;
        }
        if let Some(v) = &self.capo {
            map.serialize_entry("capo", v)?;
        }
        if let Some(v) = &self.tuning {
            map.serialize_entry("tuning", v)?;
        }
        if let Some(v) = &self.custom_frets {
            map.serialize_entry("customFrets", v)?;
        }
        if let Some(v) = &self.mpe {
            map.serialize_entry("mpe", v)?;
        }
        if let Some(v) = &self.midi_channel {
            map.serialize_entry("midiChannel", v)?;
        }
        if self.internal_synth == Some(false) {
            map.serialize_entry("internalSynth", &false)?;
        }
        if self.external_midi == Some(true) {
            map.serialize_entry("externalMidi", &true)?;
        }
        if let Some(preset) = &self.synth_preset {
            let compact =
                crate::synth::patch::compact_yaml::CompactSynthPreset::from_preset(preset, is_perc);
            if compact.is_single_line_flow_candidate()
                && compact.string_params.is_none()
                && compact.author.is_none()
                && compact.engine.is_none()
            {
                map.serialize_entry("synthPreset", &FlowMap(&compact))?;
            } else {
                map.serialize_entry("synthPreset", &compact)?;
            }
        }
        map.end()
    }
}

impl PartExt {
    pub fn is_empty(&self) -> bool {
        self.micro_fret_divisions.is_none()
            && self.fret_step_multiplier.is_none()
            && self.pitch_bend_range.is_none()
            && self.capo.is_none()
            && self.tuning.is_none()
            && self.custom_frets.is_none()
            && self.mpe.is_none()
            && self.midi_channel.is_none()
            && self.internal_synth.unwrap_or(true)
            && !self.external_midi.unwrap_or(false)
            && self.synth_preset.is_none()
    }

    /// Detects if the tuning strings specify an EDO via fractional alterations (e.g. `"-1\\41"`).
    /// If found, returns `Some(edo)` (e.g. `Some(41)`).
    /// Also checks custom frets if all frets specify `EdoStep` with a unified EDO.
    pub fn detect_tuning_edo(&self) -> Option<u8> {
        // 1. Check if explicit micro_fret_divisions is already present
        if let Some(edo) = self.micro_fret_divisions {
            return Some(edo);
        }

        // 2. Check string tunings for fractional EDO alterations (e.g. "-1\\41")
        if let Some(tuning) = &self.tuning {
            for t in tuning {
                if let Some(alter) = &t.pitch.alter {
                    match alter {
                        Alteration::Fraction(s) => {
                            if let Some((_, den_str)) = s.split_once('\\') {
                                if let Ok(edo) = den_str.trim().parse::<u8>() {
                                    if edo > 0 {
                                        return Some(edo);
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }

        // 3. Check custom frets if all frets specify EdoStep
        if let Some(frets) = &self.custom_frets {
            if !frets.is_empty() {
                let alter_mode = crate::fretboard_editor::classify_fretboard_alter_mode(frets, 293.66);
                if let crate::fretboard_editor::CustomFretboardAlterMode::UnifiedEdo { lcm_edo } = alter_mode {
                    if lcm_edo <= 100 {
                        return Some(lcm_edo as u8);
                    }
                }
            }
        }

        None
    }

    /// Detects step multiplier if custom frets specify `EdoStep`.
    pub fn detect_step_multiplier(&self) -> Option<u8> {
        if let Some(m) = self.fret_step_multiplier {
            return Some(m);
        }
        if let Some(frets) = &self.custom_frets {
            let mut g: u64 = 0;
            for f in frets {
                if let crate::fretboard_editor::FretLocationSpec::EdoStep { steps, .. } = f.spec {
                    if steps > 0 {
                        let s = steps.abs() as u64;
                        g = if g == 0 { s } else { crate::fretboard_editor::gcd_u64(g, s) };
                    }
                }
            }
            if g >= 1 && g <= 10 {
                return Some(g as u8);
            }
        }
        None
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct Part {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(rename = "shortName", default, skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kit: Option<std::collections::BTreeMap<String, KitComponent>>,
    #[serde(rename = "_c", default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(
        rename = "_x",
        default,
        deserialize_with = "deserialize_ext",
        skip_serializing_if = "PartExt::is_empty"
    )]
    pub ext: PartExt,
    #[serde(default)]
    pub measures: Vec<Measure>,
}

impl std::ops::Deref for Part {
    type Target = PartExt;
    fn deref(&self) -> &Self::Target {
        &self.ext
    }
}

impl std::ops::DerefMut for Part {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.ext
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
pub struct StringTuning {
    pub string: u8,
    #[serde(with = "flow_req")]
    pub pitch: Pitch,
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
pub struct Position {
    #[serde(with = "flow_seq_req")]
    pub fraction: [u32; 2],
}

impl Position {
    pub fn from_quarter_beats(offset: f64) -> Option<Self> {
        if offset > 0.001 {
            let num = (offset * 1000.0).round() as u32;
            let den = 4000;
            let mut a = num;
            let mut b = den;
            while b != 0 {
                let t = b;
                b = a % b;
                a = t;
            }
            Some(Self {
                fraction: [num / a, den / a],
            })
        } else {
            None
        }
    }

    pub fn from_quarter_beats_including_zero(offset: f64) -> Self {
        Self::from_quarter_beats(offset).unwrap_or(Self { fraction: [0, 1] })
    }

    pub fn to_quarter_beats(&self) -> f64 {
        if self.fraction[1] == 0 {
            0.0
        } else {
            (self.fraction[0] as f64 / self.fraction[1] as f64) * 4.0
        }
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
pub struct Span {
    pub start: String,
    pub end: String,
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
pub struct Arpeggio {
    #[serde(default, skip_serializing_if = "Option::is_none", with = "flow_opt")]
    pub position: Option<Position>,
    #[serde(with = "flow_req")]
    pub span: Span,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
    #[serde(default)]
    pub arrow: bool,
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
pub struct BeamGroup {
    #[serde(default, skip_serializing_if = "Vec::is_empty", with = "flow_seq_req")]
    pub events: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beams: Option<Vec<BeamGroup>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct Measure {
    #[serde(rename = "_c", default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beams: Option<Vec<BeamGroup>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arpeggios: Option<Vec<Arpeggio>>,
    #[serde(default)]
    pub sequences: Vec<Sequence>,
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct Sequence {
    #[serde(rename = "_c", default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(default)]
    pub content: Vec<SequenceItem>,
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
#[serde(untagged)]
pub enum SequenceItem {
    Tuplet(Tuplet),
    Grace(Grace),
    Event(Event),
}

impl SequenceItem {
    pub fn as_event(&self) -> Option<&Event> {
        match self {
            SequenceItem::Event(e) => Some(e),
            _ => None,
        }
    }

    pub fn as_event_mut(&mut self) -> Option<&mut Event> {
        match self {
            SequenceItem::Event(e) => Some(e),
            _ => None,
        }
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
pub struct Grace {
    #[serde(rename = "type")]
    pub item_type: String, // will always be "grace"
    pub content: Vec<SequenceItem>,
}

fn default_tuplet_type() -> Option<String> {
    Some("tuplet".to_string())
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
pub struct Tuplet {
    #[serde(
        rename = "type",
        default = "default_tuplet_type",
        skip_serializing_if = "Option::is_none"
    )]
    pub item_type: Option<String>,
    pub inner: TupletDuration,
    pub outer: TupletDuration,
    pub content: Vec<SequenceItem>,
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
pub struct TupletDuration {
    #[serde(with = "flow_req")]
    pub duration: Duration,
    #[serde(default = "default_multiple")]
    pub multiple: u32,
}

fn default_multiple() -> u32 {
    1
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
pub struct Slur {
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<String>,
    #[serde(rename = "startNote", default, skip_serializing_if = "Option::is_none")]
    pub start_note: Option<String>,
    #[serde(rename = "endNote", default, skip_serializing_if = "Option::is_none")]
    pub end_note: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct LyricLineExt {
    #[serde(default, alias = "extend", skip_serializing_if = "Option::is_none")]
    pub extender: Option<bool>,
}

impl LyricLineExt {
    pub fn is_empty(&self) -> bool {
        self.extender.is_none()
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct LyricLine {
    pub text: String,
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub line_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extender: Option<bool>,
    #[serde(rename = "_c", default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(
        rename = "_x",
        default,
        deserialize_with = "deserialize_ext",
        skip_serializing_if = "LyricLineExt::is_empty"
    )]
    pub ext: LyricLineExt,
}

impl LyricLine {
    pub fn is_extender(&self) -> bool {
        self.extender == Some(true) || self.ext.extender == Some(true)
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct EventLyrics {
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub lines: std::collections::BTreeMap<String, LyricLine>,
}

impl EventLyrics {
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct TextMarking {
    pub text: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub underline: bool,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "fontFamily"
    )]
    pub font_family: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "fontSize"
    )]
    pub font_size: Option<f32>,
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct EventExt {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "bowDirection"
    )]
    pub bow_direction: Option<BowDirection>,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        rename = "textMarkings"
    )]
    pub text_markings: Vec<TextMarking>,
}

impl EventExt {
    pub fn is_empty(&self) -> bool {
        self.bow_direction.is_none() && self.text_markings.is_empty()
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct KitNoteExt {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    #[serde(
        rename = "soundOverride",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub sound_override: Option<u8>,
}

impl KitNoteExt {
    pub fn is_empty(&self) -> bool {
        self.symbol.is_none() && self.sound_override.is_none()
    }
}

pub fn serialize_kit_note_ext<S: Serializer>(ext: &KitNoteExt, s: S) -> Result<S::Ok, S::Error> {
    FlowMap(ext).serialize(s)
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct KitNote {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(rename = "kitComponent")]
    pub kit_component: String,
    #[serde(
        rename = "_x",
        default,
        deserialize_with = "deserialize_ext",
        serialize_with = "serialize_kit_note_ext",
        skip_serializing_if = "KitNoteExt::is_empty"
    )]
    pub ext: KitNoteExt,
}

impl std::ops::Deref for KitNote {
    type Target = KitNoteExt;
    fn deref(&self) -> &Self::Target {
        &self.ext
    }
}

impl std::ops::DerefMut for KitNote {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.ext
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct Event {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub markings: Option<EventMarkings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(with = "flow_req")]
    pub duration: Duration,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<Note>,
    #[serde(
        rename = "kitNotes",
        default,
        skip_serializing_if = "Vec::is_empty"
    )]
    pub kit_notes: Vec<KitNote>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rest: Option<Rest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slurs: Option<Vec<Slur>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lyrics: Option<EventLyrics>,
    #[serde(rename = "_c", default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(
        rename = "_x",
        default,
        deserialize_with = "deserialize_ext",
        skip_serializing_if = "EventExt::is_empty"
    )]
    pub ext: EventExt,
}

impl Event {
    pub fn has_any_notes(&self) -> bool {
        !self.notes.is_empty() || !self.kit_notes.is_empty()
    }

    pub fn is_blank(&self) -> bool {
        self.notes.is_empty() && self.kit_notes.is_empty() && self.rest.is_none()
    }
}

impl std::ops::Deref for Event {
    type Target = EventExt;
    fn deref(&self) -> &Self::Target {
        &self.ext
    }
}

impl std::ops::DerefMut for Event {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.ext
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct Rest {}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct Duration {
    pub base: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dots: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multiple: Option<u32>,
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
pub struct Tie {
    pub target: String,
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct Tap {}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct Slide {}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct AccidentalDisplay {
    pub show: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cautionary: Option<bool>,
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct NoteExt {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muted: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub string: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fret: Option<i32>,
    #[serde(
        rename = "decimalFret",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub decimal_fret: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tap: Option<Tap>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slide: Option<Slide>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bend: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harmonic: Option<Harmonic>,
}

impl NoteExt {
    pub fn is_empty(&self) -> bool {
        self.muted.is_none()
            && self.string.is_none()
            && self.fret.is_none()
            && self.decimal_fret.is_none()
            && self.tap.is_none()
            && self.slide.is_none()
            && self.bend.is_none()
            && self.harmonic.is_none()
    }

    pub fn effective_fret(&self) -> Option<f64> {
        self.decimal_fret.or_else(|| self.fret.map(|f| f as f64))
    }

    pub fn formatted_fret(&self) -> Option<String> {
        if let Some(df) = self.decimal_fret {
            Some(crate::fretboard_editor::format_fret_number(df))
        } else {
            self.fret.map(|f| f.to_string())
        }
    }
}

pub fn serialize_note_ext<S: Serializer>(ext: &NoteExt, s: S) -> Result<S::Ok, S::Error> {
    if ext.harmonic.is_none() {
        FlowMap(ext).serialize(s)
    } else {
        ext.serialize(s)
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct Note {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(with = "flow_req")]
    pub pitch: Pitch,
    #[serde(
        rename = "accidentalDisplay",
        default,
        skip_serializing_if = "Option::is_none",
        with = "flow_opt"
    )]
    pub accidental_display: Option<AccidentalDisplay>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ties: Option<Vec<Tie>>,
    #[serde(rename = "_c", default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(
        rename = "_x",
        default,
        deserialize_with = "deserialize_ext",
        serialize_with = "serialize_note_ext",
        skip_serializing_if = "NoteExt::is_empty"
    )]
    pub ext: NoteExt,
}

impl std::ops::Deref for Note {
    type Target = NoteExt;
    fn deref(&self) -> &Self::Target {
        &self.ext
    }
}

impl std::ops::DerefMut for Note {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.ext
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
pub struct Harmonic {
    pub touch: f64,
    #[serde(rename = "soundingNote")]
    pub sounding_note: Box<Note>,
}

/// Allows `alter` to be parsed from YAML as either a raw float (0.632)
/// or an EDO fraction string ('1\19') or ratio string ('5/4').
#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
#[serde(untagged)]
pub enum Alteration {
    Value(f64),
    Fraction(String),
}

impl Alteration {
    /// Evaluates the alteration into continuous standard semitones
    pub fn as_semitones(&self) -> f64 {
        match self {
            Alteration::Value(v) => *v,
            Alteration::Fraction(s) => {
                if let Some((num, den)) = s.split_once('\\') {
                    let steps = num.trim().parse::<f64>().unwrap_or(0.0);
                    let edo = den.trim().parse::<f64>().unwrap_or(12.0);
                    if edo != 0.0 {
                        return steps * (12.0 / edo);
                    }
                } else if let Some((num, den)) = s.split_once('/') {
                    let p = num.trim().parse::<f64>().unwrap_or(0.0);
                    let q = den.trim().parse::<f64>().unwrap_or(1.0);
                    if p > 0.0 && q > 0.0 {
                        // Ratio offset from 1/1 in semitones: 12 * log2(p/q)
                        return 12.0 * (p / q).log2();
                    }
                }
                0.0
            }
        }
    }

    /// Converts an EDO fraction (`m\n`) or ratio (`p/q`) or float alteration into a 3-digit decimal
    /// `Alteration::Value` using `12 * ln(2^(m/n)) / ln(2)`.
    pub fn to_three_digit_decimal(&self) -> Alteration {
        let raw = self.as_semitones();
        let rounded = (raw * 1000.0).round() / 1000.0;
        let clean = if rounded == 0.0 { 0.0 } else { rounded };
        Alteration::Value(clean)
    }
}

impl fmt::Display for Alteration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Alteration::Value(v) => write!(f, "{}", v),
            Alteration::Fraction(s) => write!(f, "{}", s),
        }
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct PitchExt {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl PitchExt {
    pub fn is_empty(&self) -> bool {
        self.name.is_none()
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct Pitch {
    #[serde(with = "step_serde")]
    pub step: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alter: Option<Alteration>,
    pub octave: i32,
    #[serde(
        rename = "_x",
        default,
        with = "flow_opt_pitch_ext",
        skip_serializing_if = "PitchExt::is_empty"
    )]
    pub ext: PitchExt,
}

pub mod step_serde {
    use super::*;
    use serde::de::{self, Visitor};

    pub fn serialize<S: Serializer>(val: &str, s: S) -> Result<S::Ok, S::Error> {
        if !val.contains('/') && !val.contains('\\') {
            let trimmed = val.trim();
            if !trimmed.is_empty()
                && trimmed
                    .chars()
                    .all(|c| c.is_ascii_digit() || c == '.' || c == '-')
            {
                if let Ok(num) = trimmed.parse::<f64>() {
                    return s.serialize_f64(num);
                }
            }
        }
        s.serialize_str(val)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
        struct StepVisitor;
        impl<'de> Visitor<'de> for StepVisitor {
            type Value = String;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a pitch step letter, ratio string, or cents number")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<String, E> {
                Ok(v.to_string())
            }
            fn visit_string<E: de::Error>(self, v: String) -> Result<String, E> {
                Ok(v)
            }
            fn visit_f64<E: de::Error>(self, v: f64) -> Result<String, E> {
                if v.fract() == 0.0 {
                    Ok(format!("{:.1}", v))
                } else {
                    Ok(format!("{}", v))
                }
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<String, E> {
                Ok(format!("{:.1}", v as f64))
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<String, E> {
                Ok(format!("{:.1}", v as f64))
            }
        }
        d.deserialize_any(StepVisitor)
    }
}

pub mod flow_opt_pitch_ext {
    use super::*;
    pub fn serialize<S: Serializer>(val: &PitchExt, s: S) -> Result<S::Ok, S::Error> {
        val.serialize(s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<PitchExt, D::Error> {
        super::deserialize_ext(d)
    }
}

impl Pitch {
    /// Returns true if `step` is specified as a Just Intonation ratio (e.g. `"4/3"`).
    pub fn is_ratio_step(&self) -> bool {
        self.step.contains('/')
    }

    /// Returns true if `step` is specified as a cents offset (e.g. `"498.0"`).
    pub fn is_cents_step(&self) -> bool {
        !self.step.contains('/')
            && !self.step.contains('\\')
            && self
                .step
                .trim()
                .trim_end_matches('c')
                .parse::<f64>()
                .is_ok()
    }

    /// Returns true if `step` is either a ratio (`"4/3"`) or cents (`"498.0"`) rather than `"A"`..`"G"`.
    pub fn is_ratio_or_cents_step(&self) -> bool {
        self.is_ratio_step() || self.is_cents_step()
    }

    /// Returns true if `alter` is a ratio string (`"p/q"`).
    pub fn has_ratio_alter(&self) -> bool {
        matches!(&self.alter, Some(Alteration::Fraction(s)) if s.contains('/'))
    }

    /// If `step` is a ratio (`"4/3"`) or cents (`"498.0"`), returns its cents offset above `1/1`.
    pub fn step_cents_above_reference(&self) -> Option<f64> {
        let s = self.step.trim();
        if let Some((num_s, den_s)) = s.split_once('/') {
            let p = num_s.trim().parse::<f64>().ok()?;
            let q = den_s.trim().parse::<f64>().ok()?;
            if p > 0.0 && q > 0.0 {
                return Some(1200.0 * (p / q).log2());
            }
            None
        } else {
            let clean = s.trim_end_matches('c').trim();
            clean.parse::<f64>().ok()
        }
    }

    #[allow(dead_code)]
    pub fn to_midi_note(&self) -> f64 {
        self.to_midi_note_with_ref(None)
    }

    /// Computes the continuous 12-EDO MIDI note number (where `C4` = 60.0),
    /// resolving ratio/cents `step` values against `ref_note` when provided.
    pub fn to_midi_note_with_ref(&self, ref_note: Option<&ReferenceNoteSpec>) -> f64 {
        let step_val = if let Some(cents) = self.step_cents_above_reference() {
            let ref_semi = if let Some(rn) = ref_note {
                let nom = crate::fretboard_editor::extract_nominal_from_note_name(&rn.pitch.step);
                let alter_semi = rn
                    .pitch
                    .alter
                    .as_ref()
                    .map(|a| a.as_semitones())
                    .unwrap_or(0.0);
                crate::fretboard_editor::nominal_12edo_semitones(nom) + alter_semi
            } else {
                0.0
            };
            ref_semi + (cents / 100.0)
        } else {
            match self.step.as_str() {
                "C" => 0.0,
                "D" => 2.0,
                "E" => 4.0,
                "F" => 5.0,
                "G" => 7.0,
                "A" => 9.0,
                "B" => 11.0,
                other => {
                    let nom = crate::fretboard_editor::extract_nominal_from_note_name(other);
                    crate::fretboard_editor::nominal_12edo_semitones(nom)
                }
            }
        };
        let alter_val = self.alter.as_ref().map(|a| a.as_semitones()).unwrap_or(0.0);

        ((self.octave + 1) as f64) * 12.0 + step_val + alter_val
    }

    /// Converts any `Pitch` (including ratio/cents `step` or ratio `alter`) into a standard
    /// 12-EDO MNX `Pitch` with `step` in `"A"`..`"G"` and `alter` rounded to 3 decimal places.
    pub fn to_standard_12edo_pitch(&self, ref_note: Option<&ReferenceNoteSpec>) -> Pitch {
        if !self.is_ratio_or_cents_step() && !self.has_ratio_alter() {
            return Pitch {
                step: self.step.clone(),
                alter: self.alter.as_ref().map(|a| a.to_three_digit_decimal()),
                octave: self.octave,
                ext: self.ext.clone(),
            };
        }

        let total_semitones_from_c0 = self.to_midi_note_with_ref(ref_note) - 12.0;
        let nom = if let Some(name) = &self.ext.name {
            crate::fretboard_editor::extract_nominal_from_note_name(name)
        } else if !self.is_ratio_or_cents_step() {
            crate::fretboard_editor::extract_nominal_from_note_name(&self.step)
        } else {
            // Find nearest natural 12-EDO pitch class
            let semitone_in_oct = total_semitones_from_c0.rem_euclid(12.0);
            let candidates = [
                ('C', 0.0),
                ('D', 2.0),
                ('E', 4.0),
                ('F', 5.0),
                ('G', 7.0),
                ('A', 9.0),
                ('B', 11.0),
            ];
            candidates
                .iter()
                .min_by(|(_, a), (_, b)| {
                    let da = (semitone_in_oct - *a)
                        .abs()
                        .min(12.0 - (semitone_in_oct - *a).abs());
                    let db = (semitone_in_oct - *b)
                        .abs()
                        .min(12.0 - (semitone_in_oct - *b).abs());
                    da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
                })
                .map(|(c, _)| *c)
                .unwrap_or('C')
        };

        let nom_semi = crate::fretboard_editor::nominal_12edo_semitones(nom);
        let octave = ((total_semitones_from_c0 - nom_semi) / 12.0).round() as i32;
        let base_semi = (octave as f64) * 12.0 + nom_semi;
        let raw_alter = total_semitones_from_c0 - base_semi;
        let rounded = (raw_alter * 1000.0).round() / 1000.0;
        let alter = if rounded.abs() < 1e-6 {
            None
        } else {
            Some(Alteration::Value(if rounded == 0.0 {
                0.0
            } else {
                rounded
            }))
        };

        Pitch {
            step: nom.to_string(),
            alter,
            octave,
            ext: self.ext.clone(),
        }
    }
}
impl Part {
    pub fn get_string_tuning(&self, string: u8) -> Option<Pitch> {
        if let Some(tunings) = &self.ext.tuning {
            if !tunings.is_empty() {
                return tunings
                    .iter()
                    .find(|t| t.string == string)
                    .map(|t| t.pitch.clone());
            }
        }

        if !(1..=6).contains(&string) {
            return None;
        }
        let (step, octave) = STANDARD_15_STRING_TUNING[(string - 1) as usize];

        Some(Pitch {
            step: step.to_string(),
            alter: None,
            octave,
            ext: PitchExt::default(),
        })
    }

    pub fn capo_fret(&self) -> u8 {
        self.ext.capo.unwrap_or(0)
    }

    pub fn edo(&self) -> u32 {
        self.ext
            .micro_fret_divisions
            .map(|d| d as u32)
            .or_else(|| self.detect_tuning_edo().map(|d| d as u32))
            .unwrap_or(12)
    }

    pub fn step_multiplier(&self) -> i32 {
        self.ext
            .fret_step_multiplier
            .map(|m| m as i32)
            .or_else(|| self.detect_step_multiplier().map(|m| m as i32))
            .unwrap_or(1)
    }

    pub fn is_percussion(&self) -> bool {
        self.kit
            .as_ref()
            .map(|k| !k.is_empty())
            .unwrap_or(false)
    }

    pub fn percussion_midi_channel(&self) -> u8 {
        self.ext.midi_channel.unwrap_or(10).clamp(1, 16)
    }

    /// Whether this instrument part routes playback/previews to the internal synthesizer (default: `true`).
    pub fn use_internal_synth(&self) -> bool {
        self.ext.internal_synth.unwrap_or(true)
    }

    /// Whether this instrument part routes playback/previews to external MIDI (default: `false`).
    pub fn use_external_midi(&self) -> bool {
        self.ext.external_midi.unwrap_or(false)
    }

    /// Returns `(line_1_based, component_id, &KitComponent)` sorted by line index `1..=num_strings`.
    pub fn ordered_kit_lines(&self) -> Vec<(u8, String, &KitComponent)> {
        let Some(kit) = &self.kit else {
            return Vec::new();
        };
        let mut items: Vec<(u8, String, &KitComponent)> = kit
            .iter()
            .enumerate()
            .map(|(idx, (id, comp))| {
                let line = comp.ext.line.unwrap_or((idx + 1) as u8);
                (line, id.clone(), comp)
            })
            .collect();
        items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        items
    }

    pub fn kit_component_for_line(&self, line: u8) -> Option<(String, &KitComponent)> {
        let ordered = self.ordered_kit_lines();
        if let Some((_, id, comp)) = ordered.iter().find(|(l, _, _)| *l == line) {
            return Some((id.clone(), *comp));
        }
        ordered
            .get((line.saturating_sub(1)) as usize)
            .map(|(_, id, comp)| (id.clone(), *comp))
    }

    pub fn kit_line_for_component(&self, comp_id: &str) -> Option<u8> {
        let ordered = self.ordered_kit_lines();
        if let Some((idx, (line, _, _))) = ordered
            .iter()
            .enumerate()
            .find(|(_, (_, id, _))| id == comp_id)
        {
            return Some((*line).max((idx + 1) as u8));
        }
        None
    }

    pub fn num_strings(&self) -> usize {
        if let Some(kit) = &self.kit {
            if !kit.is_empty() {
                let max_line = kit.values().filter_map(|c| c.ext.line).max().unwrap_or(0) as usize;
                return max_line.max(kit.len()).max(1);
            }
        }
        self.ext
            .tuning
            .as_ref()
            .and_then(|tuning| tuning.iter().map(|t| t.string).max())
            .unwrap_or(6)
            .max(1) as usize
    }

    pub fn has_custom_frets(&self) -> bool {
        self.ext
            .custom_frets
            .as_ref()
            .map(|f| !f.is_empty())
            .unwrap_or(false)
    }

    pub fn detect_tuning_edo(&self) -> Option<u8> {
        self.ext.detect_tuning_edo()
    }

    pub fn detect_step_multiplier(&self) -> Option<u8> {
        self.ext.detect_step_multiplier()
    }

    pub fn clean_unneeded_fret_fields(&mut self) {
        let is_perc = self.is_percussion();
        self.ext.is_percussion_part = is_perc;
        if is_perc {
            self.ext.micro_fret_divisions = None;
            self.ext.fret_step_multiplier = None;
            self.ext.tuning = None;
            self.ext.custom_frets = None;
            self.ext.capo = None;
            self.ext.pitch_bend_range = None;
            self.ext.mpe = None;
            return;
        }
        let is_pure_ji = self
            .ext
            .tuning
            .as_ref()
            .map(|tunings| tunings.iter().any(|t| t.pitch.is_ratio_or_cents_step()))
            .unwrap_or(false)
            || self
                .ext
                .custom_frets
                .as_ref()
                .map(|frets| {
                    !frets.is_empty()
                        && matches!(
                            crate::fretboard_editor::classify_fretboard_alter_mode(frets, 293.66),
                            crate::fretboard_editor::CustomFretboardAlterMode::PureRatio { .. }
                        )
                })
                .unwrap_or(false);

        if is_pure_ji {
            self.ext.micro_fret_divisions = None;
            self.ext.fret_step_multiplier = None;
        } else {
            if self.ext.micro_fret_divisions.is_none() {
                if let Some(detected_edo) = self.detect_tuning_edo() {
                    self.ext.micro_fret_divisions = Some(detected_edo);
                }
            }
            if self.ext.fret_step_multiplier.is_none() {
                if let Some(m) = self.detect_step_multiplier() {
                    self.ext.fret_step_multiplier = Some(m);
                }
            }
        }
    }

    pub fn display_name(&self, idx: usize) -> String {
        self.name
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("Part {}", idx + 1))
    }

    /// Zero-allocation count of flattened events across all measures and sequences in this part.
    pub fn event_count(&self) -> usize {
        self.measures
            .iter()
            .flat_map(|m| m.sequences.iter())
            .map(|s| s.event_count())
            .sum()
    }

    /// Zero-allocation iterator over all flattened [`Event`]s in this part (including inside tuplets and grace blocks).
    pub fn events(&self) -> impl Iterator<Item = &Event> {
        self.measures
            .iter()
            .flat_map(|m| m.sequences.iter())
            .flat_map(|s| s.events())
    }

    /// Zero-allocation mutable iterator over all flattened [`Event`]s in this part.
    pub fn events_mut(&mut self) -> impl Iterator<Item = &mut Event> {
        self.measures
            .iter_mut()
            .flat_map(|m| m.sequences.iter_mut())
            .flat_map(|s| s.events_mut())
    }

    /// Zero-allocation lookup of the `idx`-th flattened [`Event`] in this part.
    pub fn nth_event(&self, idx: usize) -> Option<&Event> {
        self.events().nth(idx)
    }

    /// Zero-allocation mutable lookup of the `idx`-th flattened [`Event`] in this part.
    #[allow(dead_code)]
    pub fn nth_event_mut(&mut self, idx: usize) -> Option<&mut Event> {
        self.events_mut().nth(idx)
    }
}

impl MnxDocument {
    pub fn clean_unneeded_fret_fields(&mut self) {
        for part in &mut self.parts {
            part.clean_unneeded_fret_fields();
        }
    }

    pub fn clean_unneeded_auto_ids(&mut self) -> bool {
        fn is_auto_generated_id(id: &str) -> bool {
            let rest = if let Some(r) = id.strip_prefix("ev_") {
                r
            } else if let Some(r) = id.strip_prefix("n_") {
                r
            } else if let Some(r) = id.strip_prefix("id_") {
                r
            } else {
                return false;
            };
            let Some((ts_hex, count_dec)) = rest.split_once('_') else {
                return false;
            };
            !ts_hex.is_empty()
                && ts_hex.bytes().all(|b| b.is_ascii_hexdigit())
                && !count_dec.is_empty()
                && count_dec.bytes().all(|b| b.is_ascii_digit())
        }

        fn collect_beam_ids(
            beams: &[BeamGroup],
            referenced: &mut std::collections::HashSet<String>,
        ) {
            for bg in beams {
                for ev_id in &bg.events {
                    referenced.insert(ev_id.clone());
                }
                if let Some(sub) = &bg.beams {
                    collect_beam_ids(sub, referenced);
                }
            }
        }

        let mut referenced = std::collections::HashSet::new();
        for part in &self.parts {
            for measure in &part.measures {
                if let Some(beams) = &measure.beams {
                    collect_beam_ids(beams, &mut referenced);
                }
                if let Some(arps) = &measure.arpeggios {
                    for arp in arps {
                        referenced.insert(arp.span.start.clone());
                        referenced.insert(arp.span.end.clone());
                    }
                }
            }
            for ev in part.events() {
                if let Some(slurs) = &ev.slurs {
                    for slur in slurs {
                        referenced.insert(slur.target.clone());
                        if let Some(sn) = &slur.start_note {
                            referenced.insert(sn.clone());
                        }
                        if let Some(en) = &slur.end_note {
                            referenced.insert(en.clone());
                        }
                    }
                }
                for note in &ev.notes {
                    if let Some(ties) = &note.ties {
                        for tie in ties {
                            referenced.insert(tie.target.clone());
                        }
                    }
                    if let Some(h) = &note.ext.harmonic {
                        if let Some(ties) = &h.sounding_note.ties {
                            for tie in ties {
                                referenced.insert(tie.target.clone());
                            }
                        }
                    }
                }
            }
        }

        let mut changed = false;
        for part in &mut self.parts {
            for ev in part.events_mut() {
                if let Some(eid) = &ev.id {
                    if is_auto_generated_id(eid) && !referenced.contains(eid) {
                        ev.id = None;
                        changed = true;
                    }
                }
                for note in &mut ev.notes {
                    if let Some(nid) = &note.id {
                        if is_auto_generated_id(nid) && !referenced.contains(nid) {
                            note.id = None;
                            changed = true;
                        }
                    }
                    if let Some(h) = &mut note.ext.harmonic {
                        if let Some(snid) = &h.sounding_note.id {
                            if is_auto_generated_id(snid) && !referenced.contains(snid) {
                                h.sounding_note.id = None;
                                changed = true;
                            }
                        }
                    }
                }
                for kn in &mut ev.kit_notes {
                    if let Some(kid) = &kn.id {
                        if is_auto_generated_id(kid) && !referenced.contains(kid) {
                            kn.id = None;
                            changed = true;
                        }
                    }
                }
            }
        }
        changed
    }

    /// Runs the canonical normalization pipeline across `MnxDocument` in a deterministic order.
    /// Returns `true` if structural auto-healing (missing EDO detection or duplicate ID repair)
    /// modified the document.
    pub fn normalize(&mut self, clean_ties: bool) -> bool {
        self.ensure_measure_parity();
        let had_missing_edo = self.parts.iter().any(|p| {
            !p.is_percussion()
                && p.ext.micro_fret_divisions.is_none()
                && p.detect_tuning_edo().is_some()
        });
        self.clean_unneeded_fret_fields();
        if clean_ties {
            self.clean_dangling_ties();
        }
        self.clean_dangling_slides();
        let ids_fixed = self.ensure_unique_ids();
        self.clean_unneeded_auto_ids();
        had_missing_edo || ids_fixed
    }

    /// Exports this already-parsed `MnxDocument` directly to pretty-printed `.mnx` JSON without
    /// re-parsing YAML.
    pub fn to_mnx_export_json(&self) -> Result<String, String> {
        let mut exported = self.clone();
        exported.prepare_for_mnx_export();
        to_mnx_json_string(&exported)
    }

    pub fn ensure_measure_parity(&mut self) {
        if self.parts.is_empty() {
            return;
        }
        let max_part_len = self
            .parts
            .iter()
            .map(|p| p.measures.len())
            .max()
            .unwrap_or(0);
        let target_len = self.global.measures.len().max(max_part_len);

        while self.global.measures.len() < target_len {
            self.global.measures.push(crate::mnx::GlobalMeasure::default());
        }

        let time_sigs: Vec<TimeSignature> = (0..target_len)
            .map(|m_i| crate::validate::get_time_signature_for_measure(self, m_i))
            .collect();

        for part in &mut self.parts {
            let p_len = part.measures.len();
            if target_len > p_len {
                // Ensure the previous final measure in this part is filled to full measure capacity
                if p_len > 0 {
                    let prev_m = p_len - 1;
                    let prev_expected = time_sigs[prev_m].expected_quarter_beats();
                    if let Some(m) = part.measures.get_mut(prev_m) {
                        crate::yaml_editor::fill_measure_to_capacity_with_rests(m, prev_expected);
                    }
                }
                for m_i in p_len..target_len {
                    let expected_beats = time_sigs[m_i].expected_quarter_beats();
                    part.measures.push(crate::mnx::Measure {
                        comment: None,
                        beams: None,
                        arpeggios: None,
                        sequences: vec![crate::mnx::Sequence {
                            comment: None,
                            content: crate::yaml_editor::make_rest_items_for_beats(expected_beats),
                        }],
                    });
                }
            }
        }
    }
}

/// Zero-allocation iterator over flattened [`Event`]s within a [`Sequence`].
pub struct SequenceEvents<'a> {
    stack: [Option<std::slice::Iter<'a, SequenceItem>>; 4],
    depth: usize,
}

impl<'a> SequenceEvents<'a> {
    fn new(items: &'a [SequenceItem]) -> Self {
        let mut stack: [Option<std::slice::Iter<'a, SequenceItem>>; 4] = [None, None, None, None];
        stack[0] = Some(items.iter());
        Self { stack, depth: 1 }
    }
}

impl<'a> Iterator for SequenceEvents<'a> {
    type Item = &'a Event;

    fn next(&mut self) -> Option<Self::Item> {
        while self.depth > 0 {
            let top = self.depth - 1;
            let next_item = self.stack[top].as_mut().and_then(|it| it.next());
            match next_item {
                Some(SequenceItem::Event(ev)) => return Some(ev),
                Some(SequenceItem::Tuplet(t)) => {
                    if self.depth < self.stack.len() {
                        self.stack[self.depth] = Some(t.content.iter());
                        self.depth += 1;
                    }
                }
                Some(SequenceItem::Grace(g)) => {
                    if self.depth < self.stack.len() {
                        self.stack[self.depth] = Some(g.content.iter());
                        self.depth += 1;
                    }
                }
                None => {
                    self.stack[top] = None;
                    self.depth -= 1;
                }
            }
        }
        None
    }
}

/// Zero-allocation mutable iterator over flattened [`Event`]s within a [`Sequence`].
pub struct SequenceEventsMut<'a> {
    stack: [Option<std::slice::IterMut<'a, SequenceItem>>; 4],
    depth: usize,
}

impl<'a> SequenceEventsMut<'a> {
    fn new(items: &'a mut [SequenceItem]) -> Self {
        let mut stack: [Option<std::slice::IterMut<'a, SequenceItem>>; 4] =
            [None, None, None, None];
        stack[0] = Some(items.iter_mut());
        Self { stack, depth: 1 }
    }
}

impl<'a> Iterator for SequenceEventsMut<'a> {
    type Item = &'a mut Event;

    fn next(&mut self) -> Option<Self::Item> {
        while self.depth > 0 {
            let top = self.depth - 1;
            let next_item = self.stack[top].as_mut().and_then(|it| it.next());
            match next_item {
                Some(SequenceItem::Event(ev)) => return Some(ev),
                Some(SequenceItem::Tuplet(t)) => {
                    if self.depth < self.stack.len() {
                        self.stack[self.depth] = Some(t.content.iter_mut());
                        self.depth += 1;
                    }
                }
                Some(SequenceItem::Grace(g)) => {
                    if self.depth < self.stack.len() {
                        self.stack[self.depth] = Some(g.content.iter_mut());
                        self.depth += 1;
                    }
                }
                None => {
                    self.stack[top] = None;
                    self.depth -= 1;
                }
            }
        }
        None
    }
}

impl Sequence {
    pub fn total_beats(&self) -> f64 {
        let mut total = 0.0;
        for item in &self.content {
            total += item.total_beats();
        }
        total
    }
    pub fn event_count(&self) -> usize {
        self.content.iter().map(|i| i.event_count()).sum()
    }
    pub fn events(&self) -> SequenceEvents<'_> {
        SequenceEvents::new(&self.content)
    }
    pub fn events_mut(&mut self) -> SequenceEventsMut<'_> {
        SequenceEventsMut::new(&mut self.content)
    }
    pub fn flattened_events(&self) -> Vec<&Event> {
        self.events().collect()
    }
}

impl Tuplet {
    /// Expected total unscaled quarter-note beats inside this tuplet (`inner.duration * inner.multiple`).
    pub fn expected_inner_beats(&self) -> f64 {
        crate::validate::duration_to_quarter_beats(&self.inner.duration)
            * (self.inner.multiple as f64)
    }

    /// Expected total scaled quarter-note beats occupied by this tuplet in its parent container (`outer.duration * outer.multiple`).
    pub fn expected_outer_beats(&self) -> f64 {
        crate::validate::duration_to_quarter_beats(&self.outer.duration)
            * (self.outer.multiple as f64)
    }

    /// Actual unscaled quarter-note beats currently present in `self.content`.
    pub fn actual_inner_beats(&self) -> f64 {
        self.content.iter().map(|item| item.total_beats()).sum()
    }

    /// Scaling ratio (`expected_outer_beats / expected_inner_beats`) applied to inner durations.
    pub fn scale_factor(&self) -> f64 {
        let inner = self.expected_inner_beats();
        if inner > 0.0 {
            self.expected_outer_beats() / inner
        } else {
            1.0
        }
    }

    /// Actual scaled quarter-note beats contributed by `self.content` to the parent sequence.
    /// Equals `expected_outer_beats()` when `actual_inner_beats() == expected_inner_beats()`.
    pub fn actual_scaled_beats(&self) -> f64 {
        self.actual_inner_beats() * self.scale_factor()
    }
}

impl SequenceItem {
    pub fn event_count(&self) -> usize {
        match self {
            SequenceItem::Event(_) => 1,
            SequenceItem::Tuplet(t) => t.content.iter().map(|i| i.event_count()).sum(),
            SequenceItem::Grace(g) => g.content.iter().map(|i| i.event_count()).sum(),
        }
    }
    pub fn total_beats(&self) -> f64 {
        match self {
            SequenceItem::Event(e) => crate::validate::duration_to_quarter_beats(&e.duration),
            SequenceItem::Tuplet(t) => t.actual_scaled_beats(),
            SequenceItem::Grace(_) => 0.0,
        }
    }
    pub fn collect_events<'a>(&'a self, out: &mut Vec<&'a Event>) {
        match self {
            SequenceItem::Event(e) => out.push(e),
            SequenceItem::Tuplet(t) => {
                for inner in &t.content {
                    inner.collect_events(out);
                }
            }
            SequenceItem::Grace(g) => {
                for inner in &g.content {
                    inner.collect_events(out);
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct TupletInfo<'a> {
    pub tuplet: &'a Tuplet,
    pub event_range: std::ops::Range<usize>,
    pub inner_event_idx: usize,
}

#[derive(Debug, Clone)]
pub struct GraceInfo<'a> {
    pub grace: &'a Grace,
    pub event_range: std::ops::Range<usize>,
    pub inner_event_idx: usize,
}

impl MnxDocument {
    #[cfg(test)]
    pub fn find_event_tuplet_info(&self, flat_event_idx: usize) -> Option<TupletInfo<'_>> {
        self.find_event_tuplet_info_for_part(0, flat_event_idx)
    }

    pub fn find_event_tuplet_info_for_part(
        &self,
        part_idx: usize,
        flat_event_idx: usize,
    ) -> Option<TupletInfo<'_>> {
        let part = self.parts.get(part_idx)?;
        let mut cur_e = 0;
        for measure in &part.measures {
            for seq in &measure.sequences {
                for item in &seq.content {
                    match item {
                        SequenceItem::Event(_) => {
                            if cur_e == flat_event_idx {
                                return None;
                            }
                            cur_e += 1;
                        }
                        SequenceItem::Tuplet(t) => {
                            let count: usize = t.content.iter().map(|i| i.event_count()).sum();
                            let start = cur_e;
                            let end = cur_e + count;
                            if flat_event_idx >= start && flat_event_idx < end {
                                return Some(TupletInfo {
                                    tuplet: t,
                                    event_range: start..end,
                                    inner_event_idx: flat_event_idx - start,
                                });
                            }
                            cur_e = end;
                        }
                        SequenceItem::Grace(g) => {
                            let count: usize = g.content.iter().map(|i| i.event_count()).sum();
                            let start = cur_e;
                            let end = cur_e + count;
                            if flat_event_idx >= start && flat_event_idx < end {
                                return None; // Grace is not a Tuplet
                            }
                            cur_e = end;
                        }
                    }
                }
            }
        }
        None
    }

    #[cfg(test)]
    pub fn find_event_grace_info(&self, flat_event_idx: usize) -> Option<GraceInfo<'_>> {
        self.find_event_grace_info_for_part(0, flat_event_idx)
    }

    pub fn find_event_grace_info_for_part(
        &self,
        part_idx: usize,
        flat_event_idx: usize,
    ) -> Option<GraceInfo<'_>> {
        let part = self.parts.get(part_idx)?;
        let mut cur_e = 0;
        for measure in &part.measures {
            for seq in &measure.sequences {
                for item in &seq.content {
                    match item {
                        SequenceItem::Event(_) => {
                            if cur_e == flat_event_idx {
                                return None;
                            }
                            cur_e += 1;
                        }
                        SequenceItem::Tuplet(t) => {
                            let count: usize = t.content.iter().map(|i| i.event_count()).sum();
                            let start = cur_e;
                            let end = cur_e + count;
                            if flat_event_idx >= start && flat_event_idx < end {
                                return None; // Tuplet is not a Grace
                            }
                            cur_e = end;
                        }
                        SequenceItem::Grace(g) => {
                            let count: usize = g.content.iter().map(|i| i.event_count()).sum();
                            let start = cur_e;
                            let end = cur_e + count;
                            if flat_event_idx >= start && flat_event_idx < end {
                                return Some(GraceInfo {
                                    grace: g,
                                    event_range: start..end,
                                    inner_event_idx: flat_event_idx - start,
                                });
                            }
                            cur_e = end;
                        }
                    }
                }
            }
        }
        None
    }

    pub fn get_prior_ending_max(&self, start_m: usize) -> Option<u32> {
        if start_m == 0 {
            return None;
        }
        for k in (0..start_m).rev() {
            if let Some(gm) = self.global.measures.get(k) {
                if let Some(ending) = &gm.ending {
                    let end_cov = k + ending.duration as usize;
                    if end_cov == start_m {
                        return ending.numbers.iter().max().copied();
                    }
                }
            }
        }
        if let Some(gm) = self.global.measures.get(start_m - 1) {
            if let Some(ending) = &gm.ending {
                return ending.numbers.iter().max().copied();
            }
        }
        None
    }

    /// Converts all `Pitch` objects across the document (tuning, notes, and harmonic sounding notes)
    /// into standard 12-EDO pitch classes (`A`–`G`) with `alter` rounded to 3 decimal places.
    pub fn prepare_for_mnx_export(&mut self) {
        let ref_note = self
            .global
            .ext
            .tuning
            .as_ref()
            .and_then(|t| t.reference_note.as_ref())
            .cloned();

        fn convert_note(note: &mut Note, ref_note: Option<&ReferenceNoteSpec>) {
            note.pitch = note.pitch.to_standard_12edo_pitch(ref_note);
            if let Some(h) = &mut note.ext.harmonic {
                convert_note(&mut h.sounding_note, ref_note);
            }
        }

        for part in &mut self.parts {
            if let Some(tunings) = &mut part.ext.tuning {
                for t in tunings {
                    t.pitch = t.pitch.to_standard_12edo_pitch(ref_note.as_ref());
                }
            }
            for ev in part.events_mut() {
                for note in &mut ev.notes {
                    convert_note(note, ref_note.as_ref());
                }
            }
        }
    }
}

/// Parses `yaml_text` (automatically stripping any `#comments`), converts all `alter` fields
/// (`m\n`) to 3-digit decimals via `12 * ln(2^(m/n)) / ln(2)`, and serializes to pretty-printed `.mnx` JSON.
pub fn export_yaml_to_mnx_json(yaml_text: &str) -> Result<String, String> {
    let mut doc: MnxDocument =
        serde_saphyr::from_str(yaml_text).map_err(|e| format!("YAML parse error: {}", e))?;
    doc.prepare_for_mnx_export();
    to_mnx_json_string(&doc)
}

/// Serializes an `MnxDocument` to pretty-printed JSON.
pub fn to_mnx_json_string<T: Serialize>(value: &T) -> Result<String, String> {
    let mut ser = JsonSerializer {
        out: String::new(),
        indent: 0,
    };
    value.serialize(&mut ser).map_err(|e| e.0)?;
    ser.out.push('\n');
    Ok(ser.out)
}

#[derive(Debug)]
struct JsonError(String);

impl fmt::Display for JsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for JsonError {}

impl serde::ser::Error for JsonError {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        JsonError(msg.to_string())
    }
}

struct JsonSerializer {
    out: String,
    indent: usize,
}

impl JsonSerializer {
    fn push_indent(&mut self) {
        for _ in 0..self.indent {
            self.out.push_str("  ");
        }
    }

    fn write_escaped_str(&mut self, v: &str) {
        self.out.push('"');
        for ch in v.chars() {
            match ch {
                '"' => self.out.push_str("\\\""),
                '\\' => self.out.push_str("\\\\"),
                '\x08' => self.out.push_str("\\b"),
                '\x0c' => self.out.push_str("\\f"),
                '\n' => self.out.push_str("\\n"),
                '\r' => self.out.push_str("\\r"),
                '\t' => self.out.push_str("\\t"),
                c if (c as u32) < 0x20 => {
                    self.out.push_str(&format!("\\u{:04x}", c as u32));
                }
                c => self.out.push(c),
            }
        }
        self.out.push('"');
    }
}

struct JsonSeqSerializer<'a> {
    ser: &'a mut JsonSerializer,
    first: bool,
}

struct JsonMapSerializer<'a> {
    ser: &'a mut JsonSerializer,
    first: bool,
}

impl<'a> Serializer for &'a mut JsonSerializer {
    type Ok = ();
    type Error = JsonError;
    type SerializeSeq = JsonSeqSerializer<'a>;
    type SerializeTuple = JsonSeqSerializer<'a>;
    type SerializeTupleStruct = JsonSeqSerializer<'a>;
    type SerializeTupleVariant = serde::ser::Impossible<(), JsonError>;
    type SerializeMap = JsonMapSerializer<'a>;
    type SerializeStruct = JsonMapSerializer<'a>;
    type SerializeStructVariant = serde::ser::Impossible<(), JsonError>;

    fn serialize_bool(self, v: bool) -> Result<(), Self::Error> {
        self.out.push_str(if v { "true" } else { "false" });
        Ok(())
    }

    fn serialize_i8(self, v: i8) -> Result<(), Self::Error> {
        self.out.push_str(&v.to_string());
        Ok(())
    }

    fn serialize_i16(self, v: i16) -> Result<(), Self::Error> {
        self.out.push_str(&v.to_string());
        Ok(())
    }

    fn serialize_i32(self, v: i32) -> Result<(), Self::Error> {
        self.out.push_str(&v.to_string());
        Ok(())
    }

    fn serialize_i64(self, v: i64) -> Result<(), Self::Error> {
        self.out.push_str(&v.to_string());
        Ok(())
    }

    fn serialize_u8(self, v: u8) -> Result<(), Self::Error> {
        self.out.push_str(&v.to_string());
        Ok(())
    }

    fn serialize_u16(self, v: u16) -> Result<(), Self::Error> {
        self.out.push_str(&v.to_string());
        Ok(())
    }

    fn serialize_u32(self, v: u32) -> Result<(), Self::Error> {
        self.out.push_str(&v.to_string());
        Ok(())
    }

    fn serialize_u64(self, v: u64) -> Result<(), Self::Error> {
        self.out.push_str(&v.to_string());
        Ok(())
    }

    fn serialize_f32(self, v: f32) -> Result<(), Self::Error> {
        self.serialize_f64(v as f64)
    }

    fn serialize_f64(self, v: f64) -> Result<(), Self::Error> {
        let rounded = (v * 1000.0).round() / 1000.0;
        let clean = if rounded == 0.0 { 0.0 } else { rounded };
        if (clean - clean.round()).abs() < 1e-9 {
            self.out.push_str(&(clean.round() as i64).to_string());
        } else {
            self.out.push_str(&clean.to_string());
        }
        Ok(())
    }

    fn serialize_char(self, v: char) -> Result<(), Self::Error> {
        let mut buf = [0u8; 4];
        self.write_escaped_str(v.encode_utf8(&mut buf));
        Ok(())
    }

    fn serialize_str(self, v: &str) -> Result<(), Self::Error> {
        self.write_escaped_str(v);
        Ok(())
    }

    fn serialize_bytes(self, _v: &[u8]) -> Result<(), Self::Error> {
        Err(JsonError("bytes unsupported".to_string()))
    }

    fn serialize_none(self) -> Result<(), Self::Error> {
        self.out.push_str("null");
        Ok(())
    }

    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<(), Self::Error> {
        value.serialize(self)
    }

    fn serialize_unit(self) -> Result<(), Self::Error> {
        self.out.push_str("{}");
        Ok(())
    }

    fn serialize_unit_struct(self, _name: &'static str) -> Result<(), Self::Error> {
        self.out.push_str("{}");
        Ok(())
    }

    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
    ) -> Result<(), Self::Error> {
        self.write_escaped_str(variant);
        Ok(())
    }

    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        value: &T,
    ) -> Result<(), Self::Error> {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        value: &T,
    ) -> Result<(), Self::Error> {
        value.serialize(self)
    }

    fn serialize_seq(self, _len: Option<usize>) -> Result<Self::SerializeSeq, Self::Error> {
        self.out.push('[');
        self.indent += 1;
        Ok(JsonSeqSerializer {
            ser: self,
            first: true,
        })
    }

    fn serialize_tuple(self, len: usize) -> Result<Self::SerializeTuple, Self::Error> {
        self.serialize_seq(Some(len))
    }

    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        len: usize,
    ) -> Result<Self::SerializeTupleStruct, Self::Error> {
        self.serialize_seq(Some(len))
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleVariant, Self::Error> {
        Err(JsonError("tuple variant unsupported".to_string()))
    }

    fn serialize_map(self, _len: Option<usize>) -> Result<Self::SerializeMap, Self::Error> {
        self.out.push('{');
        self.indent += 1;
        Ok(JsonMapSerializer {
            ser: self,
            first: true,
        })
    }

    fn serialize_struct(
        self,
        _name: &'static str,
        len: usize,
    ) -> Result<Self::SerializeStruct, Self::Error> {
        self.serialize_map(Some(len))
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStructVariant, Self::Error> {
        Err(JsonError("struct variant unsupported".to_string()))
    }
}

impl<'a> serde::ser::SerializeSeq for JsonSeqSerializer<'a> {
    type Ok = ();
    type Error = JsonError;

    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Self::Error> {
        if !self.first {
            self.ser.out.push(',');
        }
        self.first = false;
        self.ser.out.push('\n');
        self.ser.push_indent();
        value.serialize(&mut *self.ser)
    }

    fn end(self) -> Result<(), Self::Error> {
        self.ser.indent -= 1;
        if !self.first {
            self.ser.out.push('\n');
            self.ser.push_indent();
        }
        self.ser.out.push(']');
        Ok(())
    }
}

impl<'a> serde::ser::SerializeTuple for JsonSeqSerializer<'a> {
    type Ok = ();
    type Error = JsonError;

    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Self::Error> {
        serde::ser::SerializeSeq::serialize_element(self, value)
    }

    fn end(self) -> Result<(), Self::Error> {
        serde::ser::SerializeSeq::end(self)
    }
}

impl<'a> serde::ser::SerializeTupleStruct for JsonSeqSerializer<'a> {
    type Ok = ();
    type Error = JsonError;

    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Self::Error> {
        serde::ser::SerializeSeq::serialize_element(self, value)
    }

    fn end(self) -> Result<(), Self::Error> {
        serde::ser::SerializeSeq::end(self)
    }
}

impl<'a> serde::ser::SerializeMap for JsonMapSerializer<'a> {
    type Ok = ();
    type Error = JsonError;

    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<(), Self::Error> {
        if !self.first {
            self.ser.out.push(',');
        }
        self.first = false;
        self.ser.out.push('\n');
        self.ser.push_indent();
        key.serialize(&mut *self.ser)?;
        self.ser.out.push_str(": ");
        Ok(())
    }

    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Self::Error> {
        value.serialize(&mut *self.ser)
    }

    fn end(self) -> Result<(), Self::Error> {
        self.ser.indent -= 1;
        if !self.first {
            self.ser.out.push('\n');
            self.ser.push_indent();
        }
        self.ser.out.push('}');
        Ok(())
    }
}

impl<'a> serde::ser::SerializeStruct for JsonMapSerializer<'a> {
    type Ok = ();
    type Error = JsonError;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Self::Error> {
        if key == "_x" {
            serde::ser::SerializeMap::serialize_key(self, key)?;
            self.ser.out.push_str("{\n");
            self.ser.indent += 1;
            self.ser.push_indent();
            self.ser.out.push_str("\"ursine\": ");
            value.serialize(&mut *self.ser)?;
            self.ser.indent -= 1;
            self.ser.out.push('\n');
            self.ser.push_indent();
            self.ser.out.push('}');
            Ok(())
        } else {
            serde::ser::SerializeMap::serialize_entry(self, key, value)
        }
    }

    fn end(self) -> Result<(), Self::Error> {
        serde::ser::SerializeMap::end(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_mnx_ties_slurs_beams() {
        let yaml = r#"
mnx:
  version: 1
global:
  measures:
    - time: { count: 4, unit: 4 }
parts:
  - measures:
      - beams:
          - events: [ev1, ev2]
        sequences:
          - content:
              - id: ev1
                duration: { base: eighth }
                notes:
                  - id: n1
                    pitch: { step: C, octave: 3 }
                    ties:
                      - target: n2
                    _x:
                      string: 6
                      fret: 8
                slurs:
                  - target: ev2
                    side: up
                    startNote: n1
                    endNote: n2
              - id: ev2
                duration: { base: eighth }
                notes:
                  - id: n2
                    pitch: { step: D, octave: 3 }
                    _x:
                      string: 6
                      fret: 10
"#;
        let doc: MnxDocument = serde_saphyr::from_str(yaml).expect("Failed to deserialize MNX");
        let measure = &doc.parts[0].measures[0];
        assert_eq!(
            measure.beams.as_ref().unwrap()[0].events,
            vec!["ev1".to_string(), "ev2".to_string()]
        );
        let seq = &measure.sequences[0];
        if let SequenceItem::Event(ev1) = &seq.content[0] {
            assert_eq!(ev1.id.as_deref(), Some("ev1"));
            assert_eq!(ev1.notes[0].id.as_deref(), Some("n1"));
            assert_eq!(ev1.notes[0].ties.as_ref().unwrap()[0].target, "n2");
            assert_eq!(ev1.slurs.as_ref().unwrap()[0].target, "ev2");
            assert_eq!(
                ev1.slurs.as_ref().unwrap()[0].start_note.as_deref(),
                Some("n1")
            );
            assert_eq!(
                ev1.slurs.as_ref().unwrap()[0].end_note.as_deref(),
                Some("n2")
            );
        } else {
            panic!("Expected Event at index 0");
        }
    }

    #[test]
    fn test_parse_tie_to_rest_let_ring() {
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
              - id: ev1
                duration: { base: quarter }
                notes:
                  - id: n1
                    pitch: { step: E, octave: 4 }
                    ties:
                      - target: rest_ev
                    _x:
                      string: 1
                      fret: 0
              - id: rest_ev
                duration: { base: quarter }
                rest: {}
"#;
        let doc: MnxDocument = serde_saphyr::from_str(yaml).expect("Failed to deserialize MNX");
        let seq = &doc.parts[0].measures[0].sequences[0];
        if let SequenceItem::Event(ev1) = &seq.content[0] {
            assert_eq!(ev1.notes[0].ties.as_ref().unwrap()[0].target, "rest_ev");
        } else {
            panic!("Expected Event at index 0");
        }
        if let SequenceItem::Event(ev2) = &seq.content[1] {
            assert!(ev2.rest.is_some());
            assert_eq!(ev2.id.as_deref(), Some("rest_ev"));
        } else {
            panic!("Expected Event at index 1");
        }
    }

    #[test]
    fn test_parse_and_serialize_tap() {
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
                notes:
                  - pitch: { step: E, octave: 4 }
                    _x:
                      string: 1
                      fret: 12
                      tap: {}
"#;
        let doc: MnxDocument =
            serde_saphyr::from_str(yaml).expect("Failed to deserialize MNX with tap");
        let note = &doc.parts[0].measures[0].sequences[0].flattened_events()[0].notes[0];
        assert!(note.tap.is_some());

        let out = serde_saphyr::to_string(&doc).expect("Failed to serialize MNX with tap");
        assert!(out.contains("tap: {}"));
    }

    #[test]
    fn test_parse_and_serialize_endings() {
        let yaml = r#"
mnx:
  version: 1
global:
  measures:
    - repeatStart: {}
      time: { count: 3, unit: 4 }
    - ending: { duration: 2, numbers: [1, 2] }
    - repeatEnd: {}
    - ending: { duration: 2, numbers: [3], open: true }
    - {}
    - {}
parts:
  - measures:
      - sequences:
          - content:
              - duration: { base: half, dots: 1 }
                notes: []
"#;
        let doc: MnxDocument = serde_saphyr::from_str(yaml).expect("Failed to deserialize MNX with endings");
        assert_eq!(doc.global.measures.len(), 6);
        assert!(doc.global.measures[0].repeat_start.is_some());
        
        let e1 = doc.global.measures[1].ending.as_ref().unwrap();
        assert_eq!(e1.duration, 2);
        assert_eq!(e1.numbers, vec![1, 2]);
        assert_eq!(e1.open, None);

        let r_end = doc.global.measures[2].repeat_end.as_ref().unwrap();
        assert_eq!(r_end.times, 2); // defaulted to 2

        let e2 = doc.global.measures[3].ending.as_ref().unwrap();
        assert_eq!(e2.duration, 2);
        assert_eq!(e2.numbers, vec![3]);
        assert_eq!(e2.open, Some(true));

        let out = serde_saphyr::to_string(&doc).expect("Failed to serialize MNX with endings");
        let doc2: MnxDocument = serde_saphyr::from_str(&out).expect("Failed to deserialize serialized endings");
        assert_eq!(doc, doc2);
    }

    #[test]
    fn test_lyrics_yaml_roundtrip() {
        let yaml = r#"---
mnx:
  version: 1
global:
  measures:
    - {}
parts:
  - measures:
      - sequences:
          - content:
              - duration: { base: quarter }
                notes: []
                lyrics:
                  lines:
                    "1":
                      text: Ooh
                      type: whole
                      _x:
                        extender: true
              - duration: { base: eighth }
                notes: []
                lyrics:
                  lines:
                    "1":
                      text: "con-"
                      type: start
              - duration: { base: eighth }
                notes: []
                lyrics:
                  lines:
                    "1":
                      text: cert
                      type: end
"#;
        let doc: MnxDocument = serde_saphyr::from_str(yaml).expect("Failed to deserialize MNX with lyrics");
        let content = &doc.parts[0].measures[0].sequences[0].content;
        assert_eq!(content.len(), 3);
        if let SequenceItem::Event(ev) = &content[0] {
            let lyr = ev.lyrics.as_ref().unwrap().lines.get("1").unwrap();
            assert_eq!(lyr.text, "Ooh");
            assert!(lyr.is_extender());
        } else {
            panic!("Expected Event");
        }
        if let SequenceItem::Event(ev) = &content[1] {
            let lyr = ev.lyrics.as_ref().unwrap().lines.get("1").unwrap();
            assert_eq!(lyr.text, "con-");
            assert_eq!(lyr.line_type.as_deref(), Some("start"));
        } else {
            panic!("Expected Event");
        }
        let out = serde_saphyr::to_string(&doc).expect("Failed to serialize MNX with lyrics");
        let doc2: MnxDocument = serde_saphyr::from_str(&out).expect("Failed to deserialize serialized lyrics");
        assert_eq!(doc, doc2);
    }

    #[test]
    fn test_export_yaml_to_mnx_json() {
        let yaml = r#"# Top-level comment to strip
mnx:
  version: 1 # inline comment
global:
  measures:
    - time: { count: 4, unit: 4 }
parts:
  - name: "Kite Guitar"
    _x:
      microFretDivisions: 41
      fretStepMultiplier: 2
      tuning:
        - string: 1
          pitch: { step: E, alter: '1\41', octave: 4 }
    measures:
      - sequences:
          - content:
              # Event comment
              - duration: { base: quarter }
                notes:
                  - pitch: { step: F, alter: '-8\41', octave: 4 }
                    _x:
                      string: 1
                      fret: 2
                      harmonic:
                        touch: 12
                        soundingNote:
                          pitch: { step: F, alter: '2\41', octave: 5 }
"#;
        let json_str = export_yaml_to_mnx_json(yaml).expect("Should export to MNX JSON");
        assert!(!json_str.contains('#'), "Comments must be stripped");
        assert!(!json_str.contains("\\41"), "EDO fractions must be converted to decimals");
        assert!(json_str.contains("\"ursine\": {"), "_x must be wrapped under vendor 'ursine': {}", json_str);
        assert!(json_str.contains("\"alter\": 0.293"), "1\\41 -> 0.293 in JSON: {}", json_str);
        assert!(json_str.contains("\"alter\": -2.341"), "-8\\41 -> -2.341 in JSON: {}", json_str);
        assert!(json_str.contains("\"alter\": 0.585"), "2\\41 -> 0.585 in JSON: {}", json_str);

        // JSON is valid YAML 1.2, so serde_saphyr can parse the exported .mnx JSON back into MnxDocument!
        let parsed: MnxDocument = serde_saphyr::from_str(&json_str).expect("Exported .mnx JSON must parse cleanly");
        assert_eq!(
            parsed.parts[0].tuning.as_ref().unwrap()[0].pitch.alter,
            Some(Alteration::Value(0.293))
        );
        let ev = parsed.parts[0].measures[0].sequences[0].flattened_events()[0];
        assert_eq!(ev.notes[0].pitch.alter, Some(Alteration::Value(-2.341)));
        assert_eq!(
            ev.notes[0].harmonic.as_ref().unwrap().sounding_note.pitch.alter,
            Some(Alteration::Value(0.585))
        );
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct EventMarkings {
    #[serde(default, skip_serializing_if = "Option::is_none", with = "flow_opt")]
    pub accent: Option<Accent>,
}

impl EventMarkings {
    pub fn is_empty(&self) -> bool {
        self.accent.is_none()
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Default)]
pub struct Accent {}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct BowDirection {
    pub direction: String,
}

impl Serialize for BowDirection {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Helper<'a> {
            direction: &'a str,
        }
        FlowMap(Helper {
            direction: &self.direction,
        })
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for BowDirection {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Helper {
            Map { direction: String },
            Str(String),
        }
        match Helper::deserialize(deserializer)? {
            Helper::Map { direction } => Ok(BowDirection { direction }),
            Helper::Str(direction) => Ok(BowDirection { direction }),
        }
    }
}

