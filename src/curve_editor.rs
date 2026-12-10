use eframe::egui::{Color32, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};

#[derive(Clone, Debug, PartialEq)]
pub struct CurveNode {
    pub anchor: Pos2,
    pub right_handle: Pos2,
    pub left_handle: Pos2,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MonotonicCurveEditor {
    pub nodes: Vec<CurveNode>,
    pub last_rect: Option<Rect>,
}

#[derive(Clone, Copy, Debug)]
pub enum CurveGridMode {
    PitchBend {
        pitch_bend_range: u8,
        micro_fret_divisions: u32,
        total_beats: f64,
        beat_unit: u32,
    },
    Tempo {
        start_bpm: f64,
        end_bpm: f64,
    },
}

impl MonotonicCurveEditor {
    pub fn new(rect: Rect) -> Self {
        let bottom_left = rect.left_bottom();
        let top_right = rect.right_top();

        let delta = top_right - bottom_left;

        Self {
            nodes: vec![
                CurveNode {
                    anchor: bottom_left,
                    left_handle: bottom_left,
                    right_handle: bottom_left + delta * 0.33,
                },
                CurveNode {
                    anchor: top_right,
                    left_handle: bottom_left + delta * 0.66,
                    right_handle: top_right,
                },
            ],
            last_rect: Some(rect),
        }
    }

    pub fn from_svg_path_normalized(path_str: &str, rect: Rect) -> Self {
        if path_str.trim().is_empty() {
            return Self::new(rect);
        }

        let mut nodes = Vec::new();
        let tokens: Vec<&str> = path_str.split_whitespace().collect();
        let mut i = 0;

        let map_x = |nx: f32| -> f32 { rect.min.x + (nx / 100.0) * rect.width() };
        let map_y = |ny: f32| -> f32 { rect.max.y - (ny / 100.0) * rect.height() };

        while i < tokens.len() {
            if tokens[i] == "M" {
                if i + 2 < tokens.len() {
                    let nx = tokens[i + 1].parse::<f32>().unwrap_or(0.0);
                    let ny = tokens[i + 2].parse::<f32>().unwrap_or(0.0);
                    let pos = Pos2::new(map_x(nx), map_y(ny));
                    nodes.push(CurveNode {
                        anchor: pos,
                        left_handle: pos,
                        right_handle: pos, // Will be updated by next C if it exists
                    });
                    i += 3;
                } else {
                    break;
                }
            } else if tokens[i] == "C" {
                if i + 6 < tokens.len() {
                    let lx = tokens[i + 1]
                        .trim_matches(',')
                        .parse::<f32>()
                        .unwrap_or(0.0);
                    let ly = tokens[i + 2]
                        .trim_matches(',')
                        .parse::<f32>()
                        .unwrap_or(0.0);
                    let rx = tokens[i + 3]
                        .trim_matches(',')
                        .parse::<f32>()
                        .unwrap_or(0.0);
                    let ry = tokens[i + 4]
                        .trim_matches(',')
                        .parse::<f32>()
                        .unwrap_or(0.0);
                    let nx = tokens[i + 5]
                        .trim_matches(',')
                        .parse::<f32>()
                        .unwrap_or(0.0);
                    let ny = tokens[i + 6]
                        .trim_matches(',')
                        .parse::<f32>()
                        .unwrap_or(0.0);

                    if let Some(last) = nodes.last_mut() {
                        last.right_handle = Pos2::new(map_x(lx), map_y(ly));
                    }

                    let pos = Pos2::new(map_x(nx), map_y(ny));
                    nodes.push(CurveNode {
                        anchor: pos,
                        left_handle: Pos2::new(map_x(rx), map_y(ry)),
                        right_handle: pos, // default right handle
                    });
                    i += 7;
                } else {
                    break;
                }
            } else {
                i += 1;
            }
        }

        if nodes.len() >= 2 {
            Self {
                nodes,
                last_rect: Some(rect),
            }
        } else {
            Self::new(rect)
        }
    }

    pub fn to_svg_path_normalized(&self) -> String {
        let rect = self.last_rect.unwrap();
        // Output normalized 0.0 to 100.0 coords
        let mut path = String::new();
        for (i, node) in self.nodes.iter().enumerate() {
            let nx = ((node.anchor.x - rect.min.x) / rect.width() * 100.0).clamp(0.0, 100.0);
            let ny = ((rect.max.y - node.anchor.y) / rect.height() * 100.0).clamp(0.0, 100.0);

            if i == 0 {
                path.push_str(&format!("M {:.1} {:.1} ", nx, ny));
            } else {
                let prev = &self.nodes[i - 1];
                let lx =
                    ((prev.right_handle.x - rect.min.x) / rect.width() * 100.0).clamp(0.0, 100.0);
                let ly =
                    ((rect.max.y - prev.right_handle.y) / rect.height() * 100.0).clamp(0.0, 100.0);

                let rx =
                    ((node.left_handle.x - rect.min.x) / rect.width() * 100.0).clamp(0.0, 100.0);
                let ry =
                    ((rect.max.y - node.left_handle.y) / rect.height() * 100.0).clamp(0.0, 100.0);

                path.push_str(&format!(
                    "C {:.1} {:.1}, {:.1} {:.1}, {:.1} {:.1} ",
                    lx, ly, rx, ry, nx, ny
                ));
            }
        }
        path.trim().to_string()
    }

    fn anchor_x_bounds(&self, index: usize, rect_bounds: Rect) -> (f32, f32) {
        let min_x = if index == 0 {
            rect_bounds.min.x
        } else {
            self.nodes[index - 1].anchor.x
        };

        let max_x = if index == self.nodes.len() - 1 {
            rect_bounds.max.x
        } else {
            self.nodes[index + 1].anchor.x
        };

        (min_x, max_x)
    }

    fn handle_x_bounds(&self, index: usize, is_right_handle: bool) -> (f32, f32) {
        let anchor_x = self.nodes[index].anchor.x;

        if is_right_handle {
            let next_x = if index < self.nodes.len() - 1 {
                self.nodes[index + 1].anchor.x
            } else {
                anchor_x
            };
            (anchor_x, next_x)
        } else {
            let prev_x = if index > 0 {
                self.nodes[index - 1].anchor.x
            } else {
                anchor_x
            };
            (prev_x, anchor_x)
        }
    }

    /// Removes an interior anchor node at `idx`. Endpoints (`0` and `len - 1`) and
    /// two-node curves cannot be removed. Preserves monotonic handle bounds.
    pub fn remove_node(&mut self, idx: usize) -> bool {
        if self.nodes.len() <= 2 || idx == 0 || idx + 1 >= self.nodes.len() {
            return false;
        }
        self.nodes.remove(idx);
        let prev_x = self.nodes[idx - 1].anchor.x;
        let next_x = self.nodes[idx].anchor.x;
        self.nodes[idx - 1].right_handle.x =
            self.nodes[idx - 1].right_handle.x.clamp(prev_x, next_x);
        self.nodes[idx].left_handle.x =
            self.nodes[idx].left_handle.x.clamp(prev_x, next_x);
        if self.nodes[idx - 1].right_handle.x > self.nodes[idx].left_handle.x {
            let mid = (self.nodes[idx - 1].right_handle.x + self.nodes[idx].left_handle.x) * 0.5;
            self.nodes[idx - 1].right_handle.x = mid;
            self.nodes[idx].left_handle.x = mid;
        }
        if let Some(rect) = self.last_rect {
            self.enforce_bounds(rect);
        }
        true
    }

    fn enforce_bounds(&mut self, rect: Rect) {
        for i in 0..self.nodes.len() {
            let (l_min, l_max) = self.handle_x_bounds(i, false);
            self.nodes[i].left_handle.x = self.nodes[i].left_handle.x.clamp(l_min, l_max);
            self.nodes[i].left_handle.y =
                self.nodes[i].left_handle.y.clamp(rect.min.y, rect.max.y);

            let (r_min, r_max) = self.handle_x_bounds(i, true);
            self.nodes[i].right_handle.x = self.nodes[i].right_handle.x.clamp(r_min, r_max);
            self.nodes[i].right_handle.y =
                self.nodes[i].right_handle.y.clamp(rect.min.y, rect.max.y);

            self.nodes[i].anchor.x = self.nodes[i].anchor.x.clamp(rect.min.x, rect.max.x);
            self.nodes[i].anchor.y = self.nodes[i].anchor.y.clamp(rect.min.y, rect.max.y);
        }

        // Ensure handles between adjacent nodes never cross (which breaks monotonicity)
        for i in 0..self.nodes.len().saturating_sub(1) {
            if self.nodes[i].right_handle.x > self.nodes[i + 1].left_handle.x {
                let mid = (self.nodes[i].right_handle.x + self.nodes[i + 1].left_handle.x) / 2.0;
                self.nodes[i].right_handle.x = mid;
                self.nodes[i + 1].left_handle.x = mid;
            }
        }
    }

    pub fn ui(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        pitch_bend_range: u8,
        micro_fret_divisions: u32,
    ) -> Response {
        self.ui_with_mode(
            ui,
            rect,
            CurveGridMode::PitchBend {
                pitch_bend_range,
                micro_fret_divisions,
                total_beats: 0.0,
                beat_unit: 4,
            },
        )
    }

    /// Renders the monotonic Bezier curve editor with mode-specific background grid,
    /// beat ticks, BPM badges, and double-click point add/remove interactions.
    pub fn ui_with_mode(&mut self, ui: &mut Ui, rect: Rect, mode: CurveGridMode) -> Response {
        if let Some(last) = self.last_rect {
            if last != rect {
                for node in &mut self.nodes {
                    let map_pos = |p: Pos2| -> Pos2 {
                        let nx = (p.x - last.min.x) / last.width().max(1.0);
                        let ny = (p.y - last.min.y) / last.height().max(1.0);
                        Pos2::new(
                            rect.min.x + nx * rect.width(),
                            rect.min.y + ny * rect.height(),
                        )
                    };
                    node.anchor = map_pos(node.anchor);
                    node.left_handle = map_pos(node.left_handle);
                    node.right_handle = map_pos(node.right_handle);
                }
                self.last_rect = Some(rect);
            }
        } else {
            self.last_rect = Some(rect);
        }

        let response = ui.allocate_rect(rect, Sense::click_and_drag());
        self.enforce_bounds(rect);

        let painter = ui.painter().clone();
        let point_radius = 6.0;
        let curve_stroke = Stroke::new(3.0, Color32::LIGHT_BLUE);
        let handle_line_stroke = Stroke::new(1.5, Color32::GRAY);

        // Pass A: Anchor & handle interaction before painting so additions/removals apply cleanly.
        let mut double_clicked_anchor = false;
        let mut removed_idx: Option<usize> = None;
        let node_count = self.nodes.len();
        for i in 0..node_count {
            let anchor_rect =
                Rect::from_center_size(self.nodes[i].anchor, Vec2::splat(point_radius * 3.0));
            let anchor_resp = ui.interact(
                anchor_rect,
                ui.id().with(("anchor", i)),
                Sense::click_and_drag(),
            );
            if anchor_resp.double_clicked() {
                double_clicked_anchor = true;
                if i > 0 && i + 1 < node_count && node_count > 2 {
                    removed_idx = Some(i);
                }
            } else if anchor_resp.dragged() {
                let delta = anchor_resp.drag_delta();
                let bounds = self.anchor_x_bounds(i, rect);
                self.nodes[i].anchor.x =
                    (self.nodes[i].anchor.x + delta.x).clamp(bounds.0, bounds.1);
                self.nodes[i].anchor.y =
                    (self.nodes[i].anchor.y + delta.y).clamp(rect.min.y, rect.max.y);
                self.nodes[i].left_handle += delta;
                self.nodes[i].right_handle += delta;
            }
        }

        if removed_idx.is_none() && !double_clicked_anchor {
            for i in 0..node_count {
                if i < node_count - 1 {
                    self.interact_handle(ui, i, true, point_radius);
                }
                if i > 0 {
                    self.interact_handle(ui, i, false, point_radius);
                }
            }
        }

        if let Some(idx) = removed_idx {
            self.remove_node(idx);
        } else if !double_clicked_anchor && response.double_clicked() {
            if let Some(pos) = response.interact_pointer_pos() {
                let near_existing = self
                    .nodes
                    .iter()
                    .any(|n| n.anchor.distance(pos) <= point_radius * 2.5);
                if !near_existing {
                    self.insert_node_at_x(pos);
                }
            }
        }

        self.enforce_bounds(rect);

        // Pass B: Background & mode-specific gridlines.
        painter.rect_filled(rect, 0.0, Color32::from_rgb(30, 30, 30));
        painter.line_segment(
            [Pos2::new(rect.min.x, rect.min.y), Pos2::new(rect.max.x, rect.min.y)],
            Stroke::new(1.0, Color32::from_rgb(100, 100, 100)),
        );
        painter.line_segment(
            [Pos2::new(rect.min.x, rect.max.y), Pos2::new(rect.max.x, rect.max.y)],
            Stroke::new(1.0, Color32::from_rgb(100, 100, 100)),
        );

        match mode {
            CurveGridMode::PitchBend {
                pitch_bend_range,
                micro_fret_divisions,
                total_beats,
                beat_unit,
            } => {
                let pb_semitones = pitch_bend_range.max(1) as f32;
                let step_semitones = 12.0 / micro_fret_divisions.max(1) as f32;
                let max_step = (pb_semitones / step_semitones).floor() as u32;

                for i in 1..=max_step {
                    let fraction = (i as f32 * step_semitones) / pb_semitones;
                    let y = rect.max.y - fraction * rect.height();
                    painter.line_segment(
                        [Pos2::new(rect.min.x, y), Pos2::new(rect.max.x, y)],
                        Stroke::new(1.0, Color32::from_rgb(60, 60, 60)),
                    );
                    painter.text(
                        Pos2::new(rect.min.x + 4.0, y - 6.0),
                        eframe::egui::Align2::LEFT_BOTTOM,
                        format!("+{} step{}", i, if i == 1 { "" } else { "s" }),
                        eframe::egui::FontId::proportional(10.0),
                        Color32::from_rgb(120, 120, 120),
                    );
                }

                if total_beats > 0.0 {
                    let sub_step = if total_beats >= 2.0 {
                        0.5
                    } else if total_beats > 0.5 {
                        0.25
                    } else {
                        (total_beats / 4.0).max(0.0625)
                    };
                    let (_, _) = ui.allocate_exact_size(Vec2::new(rect.width(), 18.0), Sense::hover());
                    let tick_label_color = ui.visuals().weak_text_color();

                    // Vertical sub-beat guide lines and ticks
                    let mut b = sub_step;
                    while b < total_beats - 1e-4 {
                        let frac = (b / total_beats) as f32;
                        let x = rect.min.x + frac * rect.width();
                        let is_whole_beat = (b - b.round()).abs() < 1e-4;
                        let (line_color, tick_len) = if is_whole_beat {
                            (Color32::from_rgb(82, 82, 92), 7.0)
                        } else {
                            (Color32::from_rgb(48, 48, 54), 4.0)
                        };
                        painter.line_segment(
                            [Pos2::new(x, rect.min.y), Pos2::new(x, rect.max.y)],
                            Stroke::new(if is_whole_beat { 1.2 } else { 1.0 }, line_color),
                        );
                        painter.line_segment(
                            [Pos2::new(x, rect.max.y), Pos2::new(x, rect.max.y + tick_len)],
                            Stroke::new(1.0, tick_label_color),
                        );
                        if is_whole_beat {
                            painter.text(
                                Pos2::new(x, rect.max.y + 8.0),
                                eframe::egui::Align2::CENTER_TOP,
                                format!("{}", b.round() as i32),
                                eframe::egui::FontId::proportional(9.5),
                                tick_label_color,
                            );
                        }
                        b += sub_step;
                    }

                    // Endpoint ticks (0 and total_beats)
                    painter.line_segment(
                        [Pos2::new(rect.min.x, rect.max.y), Pos2::new(rect.min.x, rect.max.y + 7.0)],
                        Stroke::new(1.0, tick_label_color),
                    );
                    painter.text(
                        Pos2::new(rect.min.x, rect.max.y + 8.0),
                        eframe::egui::Align2::LEFT_TOP,
                        "0",
                        eframe::egui::FontId::proportional(9.5),
                        tick_label_color,
                    );
                    painter.line_segment(
                        [Pos2::new(rect.max.x, rect.max.y), Pos2::new(rect.max.x, rect.max.y + 7.0)],
                        Stroke::new(1.0, tick_label_color),
                    );
                    let end_beat_txt = if (total_beats - total_beats.round()).abs() < 0.01 {
                        format!("{} (1/{} beat)", total_beats.round() as i32, beat_unit.max(1))
                    } else {
                        format!("{:.2} (1/{} beat)", total_beats, beat_unit.max(1))
                    };
                    painter.text(
                        Pos2::new(rect.max.x, rect.max.y + 8.0),
                        eframe::egui::Align2::RIGHT_TOP,
                        end_beat_txt,
                        eframe::egui::FontId::proportional(9.5),
                        tick_label_color,
                    );
                }
            }
            CurveGridMode::Tempo { .. } => {
                for frac in [0.25_f32, 0.5, 0.75] {
                    let y = rect.max.y - frac * rect.height();
                    painter.line_segment(
                        [Pos2::new(rect.min.x, y), Pos2::new(rect.max.x, y)],
                        Stroke::new(1.0, Color32::from_rgb(55, 55, 62)),
                    );
                }
            }
        }

        // Bezier segments
        for i in 0..self.nodes.len().saturating_sub(1) {
            let p0 = self.nodes[i].anchor;
            let p1 = self.nodes[i].right_handle;
            let p2 = self.nodes[i + 1].left_handle;
            let p3 = self.nodes[i + 1].anchor;
            let bezier = eframe::epaint::CubicBezierShape::from_points_stroke(
                [p0, p1, p2, p3],
                false,
                Color32::TRANSPARENT,
                curve_stroke,
            );
            painter.add(bezier);
        }

        // Handles and anchors
        for i in 0..self.nodes.len() {
            if i < self.nodes.len() - 1 {
                self.paint_handle(&painter, i, true, handle_line_stroke, point_radius);
            }
            if i > 0 {
                self.paint_handle(&painter, i, false, handle_line_stroke, point_radius);
            }
            painter.circle_filled(self.nodes[i].anchor, point_radius, Color32::WHITE);
            painter.circle_stroke(
                self.nodes[i].anchor,
                point_radius,
                Stroke::new(1.0, Color32::BLACK),
            );
        }

        // Mode-specific anchor overlays (exact BPM box on each Tempo node)
        if let CurveGridMode::Tempo { start_bpm, end_bpm } = mode {
            let min_bpm = start_bpm.min(end_bpm);
            let max_bpm = start_bpm.max(end_bpm);
            for node in &self.nodes {
                let ny = ((rect.max.y - node.anchor.y) / rect.height().max(1.0)).clamp(0.0, 1.0)
                    as f64;
                let bpm = min_bpm + ny * (max_bpm - min_bpm);
                let label = if (bpm - bpm.round()).abs() < 0.05 {
                    format!("{:.0}", bpm.round())
                } else {
                    format!("{:.1}", bpm)
                };
                let galley = painter.layout_no_wrap(
                    label,
                    eframe::egui::FontId::proportional(10.0),
                    Color32::WHITE,
                );
                let pad = Vec2::new(4.0, 2.0);
                let box_size = galley.size() + pad * 2.0;
                let place_below = (node.anchor.y - rect.min.y) < (box_size.y + 12.0);
                let box_y = if place_below {
                    (node.anchor.y + point_radius + 4.0).min(rect.max.y - box_size.y - 2.0)
                } else {
                    (node.anchor.y - point_radius - box_size.y - 4.0).max(rect.min.y + 2.0)
                };
                let box_x = (node.anchor.x - box_size.x * 0.5)
                    .clamp(rect.min.x + 2.0, (rect.max.x - box_size.x - 2.0).max(rect.min.x + 2.0));
                let box_rect = Rect::from_min_size(Pos2::new(box_x, box_y), box_size);
                painter.rect_filled(
                    box_rect,
                    3.0,
                    Color32::from_rgba_unmultiplied(18, 18, 28, 225),
                );
                painter.rect_stroke(
                    box_rect,
                    3.0,
                    Stroke::new(1.0, Color32::from_rgb(130, 140, 170)),
                    eframe::egui::StrokeKind::Inside,
                );
                painter.galley(box_rect.min + pad, galley, Color32::WHITE);
            }
        }

        response
    }

    fn interact_handle(&mut self, ui: &mut Ui, index: usize, is_right: bool, radius: f32) {
        let handle_pos = if is_right {
            self.nodes[index].right_handle
        } else {
            self.nodes[index].left_handle
        };
        let rect = Rect::from_center_size(handle_pos, Vec2::splat(radius * 3.0));
        let id = ui.id().with(("handle", index, is_right));
        let resp = ui.interact(rect, id, Sense::drag());

        if resp.dragged() {
            let bounds = self.handle_x_bounds(index, is_right);
            let target = if is_right {
                &mut self.nodes[index].right_handle
            } else {
                &mut self.nodes[index].left_handle
            };
            target.x = (target.x + resp.drag_delta().x).clamp(bounds.0, bounds.1);
            target.y += resp.drag_delta().y;
        }
    }

    fn paint_handle(
        &self,
        painter: &eframe::egui::Painter,
        index: usize,
        is_right: bool,
        stroke: Stroke,
        radius: f32,
    ) {
        let (handle_pos, anchor_pos) = if is_right {
            (self.nodes[index].right_handle, self.nodes[index].anchor)
        } else {
            (self.nodes[index].left_handle, self.nodes[index].anchor)
        };
        painter.line_segment([anchor_pos, handle_pos], stroke);
        painter.circle_filled(handle_pos, radius * 0.8, Color32::YELLOW);
        painter.circle_stroke(handle_pos, radius * 0.8, Stroke::new(1.0, Color32::BLACK));
    }

    fn insert_node_at_x(&mut self, pos: Pos2) {
        let insert_idx = self.nodes.partition_point(|n| n.anchor.x < pos.x);

        let new_node = CurveNode {
            anchor: pos,
            left_handle: pos + Vec2::new(-20.0, 0.0),
            right_handle: pos + Vec2::new(20.0, 0.0),
        };

        self.nodes.insert(insert_idx, new_node);
        if let Some(rect) = self.last_rect {
            self.enforce_bounds(rect);
        }
    }
}

pub fn parse_bend_string(val: &str, rect: Rect) -> MonotonicCurveEditor {
    MonotonicCurveEditor::from_svg_path_normalized(val, rect)
}

impl MonotonicCurveEditor {
    pub fn sample_y_at_x(&self, target_x: f32) -> f32 {
        if self.nodes.is_empty() {
            return 0.0;
        }
        if target_x <= self.nodes[0].anchor.x {
            return self.nodes[0].anchor.y;
        }
        if target_x >= self.nodes.last().unwrap().anchor.x {
            return self.nodes.last().unwrap().anchor.y;
        }

        // Find segment
        for i in 0..self.nodes.len() - 1 {
            let p0 = self.nodes[i].anchor;
            let p3 = self.nodes[i + 1].anchor;
            if target_x >= p0.x && target_x <= p3.x {
                let p1 = self.nodes[i].right_handle;
                let p2 = self.nodes[i + 1].left_handle;

                // Binary search for t
                let mut t_low = 0.0;
                let mut t_high = 1.0;
                let mut t = 0.5;
                for _ in 0..20 {
                    t = (t_low + t_high) / 2.0;
                    let u = 1.0 - t;
                    let current_x = u * u * u * p0.x
                        + 3.0 * u * u * t * p1.x
                        + 3.0 * u * t * t * p2.x
                        + t * t * t * p3.x;
                    if current_x < target_x {
                        t_low = t;
                    } else {
                        t_high = t;
                    }
                }
                let u = 1.0 - t;
                let current_y = u * u * u * p0.y
                    + 3.0 * u * u * t * p1.y
                    + 3.0 * u * t * t * p2.y
                    + t * t * t * p3.y;
                return current_y;
            }
        }
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::pos2;

    #[test]
    fn test_remove_node_preserves_endpoints_and_monotonicity() {
        let rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 100.0));
        let mut editor = MonotonicCurveEditor::new(rect);
        assert_eq!(editor.nodes.len(), 2);

        editor.insert_node_at_x(pos2(30.0, 70.0));
        editor.insert_node_at_x(pos2(70.0, 25.0));
        assert_eq!(editor.nodes.len(), 4);

        // Endpoints cannot be removed
        assert!(!editor.remove_node(0));
        assert!(!editor.remove_node(3));
        assert_eq!(editor.nodes.len(), 4);

        // Interior node removal succeeds and keeps monotonic bounds
        assert!(editor.remove_node(1));
        assert_eq!(editor.nodes.len(), 3);
        assert!((editor.nodes[0].anchor.x - 0.0).abs() < 1e-4);
        assert!((editor.nodes[1].anchor.x - 70.0).abs() < 1e-4);
        assert!((editor.nodes[2].anchor.x - 100.0).abs() < 1e-4);

        for i in 0..editor.nodes.len() - 1 {
            assert!(editor.nodes[i].anchor.x <= editor.nodes[i].right_handle.x + 1e-4);
            assert!(editor.nodes[i].right_handle.x <= editor.nodes[i + 1].left_handle.x + 1e-4);
            assert!(editor.nodes[i + 1].left_handle.x <= editor.nodes[i + 1].anchor.x + 1e-4);
        }
    }
}
