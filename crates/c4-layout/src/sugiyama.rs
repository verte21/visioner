use std::collections::{BTreeMap, BTreeSet};

use c4_model::{EntityPath, ProjectedScopeGraph};
use serde::{Deserialize, Serialize};

use crate::bezier_router::{RoutedEdgeLayout, route_edges};
use crate::typography::EmbeddedFontMetrics;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    pub fn center(&self) -> Point {
        Point::new(self.x + self.width * 0.5, self.y + self.height * 0.5)
    }

    pub fn contains(&self, pt: Point) -> bool {
        pt.x >= self.x && pt.x <= self.right() && pt.y >= self.y && pt.y <= self.bottom()
    }

    pub fn intersects(&self, other: &Rect) -> bool {
        self.x < other.right()
            && self.right() > other.x
            && self.y < other.bottom()
            && self.bottom() > other.y
    }

    pub fn expand(&self, margin: f32) -> Rect {
        Rect::new(
            self.x - margin,
            self.y - margin,
            self.width + margin * 2.0,
            self.height + margin * 2.0,
        )
    }

    pub fn union(&self, other: &Rect) -> Rect {
        let x0 = self.x.min(other.x);
        let y0 = self.y.min(other.y);
        let x1 = self.right().max(other.right());
        let y1 = self.bottom().max(other.bottom());
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeCardLayout {
    pub path: EntityPath,
    pub rect: Rect,
    pub rank: usize,
    pub is_external_neighbor: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoundaryFrameLayout {
    pub path: EntityPath,
    pub label: String,
    pub rect: Rect,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScopeLayout {
    pub boundary: Option<BoundaryFrameLayout>,
    pub nodes: BTreeMap<EntityPath, NodeCardLayout>,
    pub edges: Vec<RoutedEdgeLayout>,
    pub world_bounds: Rect,
}

pub fn layout_scope(graph: &ProjectedScopeGraph, metrics: &EmbeddedFontMetrics) -> ScopeLayout {
    let internal_ids: Vec<EntityPath> = graph
        .internal_entities
        .iter()
        .map(|e| e.path.clone())
        .collect();
    let internal_set: BTreeSet<EntityPath> = internal_ids.iter().cloned().collect();

    let mut sizes: BTreeMap<EntityPath, (f32, f32)> = BTreeMap::new();
    for entity in &graph.internal_entities {
        let reserve_badge = graph
            .runtime_badge_entities
            .iter()
            .any(|p| p.is_same_or_descendant_of(&entity.path));
        sizes.insert(
            entity.path.clone(),
            metrics.measure_card_dimensions_with_badge(entity, false, reserve_badge),
        );
    }
    for neighbor in &graph.external_context_neighbors {
        let reserve_badge = graph
            .runtime_badge_entities
            .iter()
            .any(|p| p.is_same_or_descendant_of(&neighbor.path));
        sizes.insert(
            neighbor.path.clone(),
            metrics.measure_card_dimensions_with_badge(neighbor, true, reserve_badge),
        );
    }

    let mut outgoing: BTreeMap<EntityPath, Vec<EntityPath>> = BTreeMap::new();
    let mut incoming: BTreeMap<EntityPath, Vec<EntityPath>> = BTreeMap::new();
    for id in &internal_ids {
        outgoing.insert(id.clone(), Vec::new());
        incoming.insert(id.clone(), Vec::new());
    }
    for rel in &graph.relationships {
        if internal_set.contains(&rel.from) && internal_set.contains(&rel.to) && rel.from != rel.to {
            if let Some(list) = outgoing.get_mut(&rel.from) {
                if !list.contains(&rel.to) {
                    list.push(rel.to.clone());
                }
            }
            if let Some(list) = incoming.get_mut(&rel.to) {
                if !list.contains(&rel.from) {
                    list.push(rel.from.clone());
                }
            }
        }
    }

    let has_internal_edges = outgoing.values().any(|v| !v.is_empty());
    let (mut layers, max_rank) = if !has_internal_edges && internal_ids.len() >= 4 {
        let cols = (internal_ids.len() as f32).sqrt().ceil().max(2.0) as usize;
        let rows_per_col = internal_ids.len().div_ceil(cols);
        let mut grid_layers: Vec<Vec<EntityPath>> = Vec::new();
        for chunk in internal_ids.chunks(rows_per_col) {
            grid_layers.push(chunk.to_vec());
        }
        let max_r = grid_layers.len().saturating_sub(1);
        (grid_layers, max_r)
    } else {
        let ranks = assign_acyclic_ranks(&internal_ids, &outgoing, &incoming);
        let max_r = ranks.values().copied().max().unwrap_or(0);
        let mut ranked_layers: Vec<Vec<EntityPath>> = vec![Vec::new(); max_r + 1];
        for id in &internal_ids {
            let r = *ranks.get(id).unwrap_or(&0);
            ranked_layers[r].push(id.clone());
        }
        (ranked_layers, max_r)
    };

    for _ in 0..4 {
        for r in 1..layers.len() {
            let prev_positions: BTreeMap<EntityPath, f32> = layers[r - 1]
                .iter()
                .enumerate()
                .map(|(i, id)| (id.clone(), i as f32))
                .collect();
            let curr_positions: BTreeMap<EntityPath, f32> = layers[r]
                .iter()
                .enumerate()
                .map(|(i, id)| (id.clone(), i as f32))
                .collect();
            layers[r].sort_by(|a, b| {
                let fa = curr_positions.get(a).copied().unwrap_or(0.0);
                let fb = curr_positions.get(b).copied().unwrap_or(0.0);
                let ba = barycenter(incoming.get(a), &prev_positions, fa);
                let bb = barycenter(incoming.get(b), &prev_positions, fb);
                ba.partial_cmp(&bb).unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        for r in (0..layers.len().saturating_sub(1)).rev() {
            let next_positions: BTreeMap<EntityPath, f32> = layers[r + 1]
                .iter()
                .enumerate()
                .map(|(i, id)| (id.clone(), i as f32))
                .collect();
            let curr_positions: BTreeMap<EntityPath, f32> = layers[r]
                .iter()
                .enumerate()
                .map(|(i, id)| (id.clone(), i as f32))
                .collect();
            layers[r].sort_by(|a, b| {
                let fa = curr_positions.get(a).copied().unwrap_or(0.0);
                let fb = curr_positions.get(b).copied().unwrap_or(0.0);
                let ba = barycenter(outgoing.get(a), &next_positions, fa);
                let bb = barycenter(outgoing.get(b), &next_positions, fb);
                ba.partial_cmp(&bb).unwrap_or(std::cmp::Ordering::Equal)
            });
        }
    }

    let v_gap = 112.0f32;
    let mut nodes: BTreeMap<EntityPath, NodeCardLayout> = BTreeMap::new();

    let mut node_rank: BTreeMap<EntityPath, usize> = BTreeMap::new();
    for (rank, layer) in layers.iter().enumerate() {
        for id in layer {
            node_rank.insert(id.clone(), rank);
        }
    }
    let mut col_gaps: Vec<f32> = Vec::with_capacity(layers.len().saturating_sub(1));
    for rank in 0..layers.len().saturating_sub(1) {
        let mut count = 0usize;
        let mut max_label_w = 0.0f32;
        for rel in &graph.relationships {
            if let (Some(&rf), Some(&rt)) = (node_rank.get(&rel.from), node_rank.get(&rel.to))
                && rf.min(rt) == rank
                && rf.max(rt) == rank + 1
            {
                count += 1;
                max_label_w = max_label_w.max(estimate_edge_pill_world_width(rel, metrics));
            }
        }
        let gap = ((196.0_f32).max(max_label_w + 38.0)
            + (count.saturating_sub(2) as f32 * 16.0).min(48.0))
            .clamp(196.0, 284.0);
        col_gaps.push(gap);
    }

    let layer_widths: Vec<f32> = layers
        .iter()
        .map(|layer| {
            layer
                .iter()
                .map(|id| sizes.get(id).map(|s| s.0).unwrap_or(200.0))
                .fold(0.0f32, f32::max)
        })
        .collect();
    let layer_heights: Vec<f32> = layers
        .iter()
        .map(|layer| {
            let sum_h: f32 = layer
                .iter()
                .map(|id| sizes.get(id).map(|s| s.1).unwrap_or(90.0))
                .sum();
            let gaps = layer.len().saturating_sub(1) as f32 * v_gap;
            sum_h + gaps
        })
        .collect();
    let max_layer_h = layer_heights.iter().copied().fold(0.0f32, f32::max);

    let mut cur_x = 0.0f32;
    let mut layer_x_info: Vec<(f32, f32, f32)> = Vec::with_capacity(layers.len());
    for (rank, layer) in layers.iter().enumerate() {
        let col_w = layer_widths[rank];
        let col_h = layer_heights[rank];
        let start_y = (max_layer_h - col_h) * 0.5;
        layer_x_info.push((cur_x, col_w, start_y));
        restack_internal_column(layer, rank, cur_x, col_w, start_y, v_gap, &sizes, &mut nodes);
        let h_gap = col_gaps.get(rank).copied().unwrap_or(196.0);
        cur_x += col_w + h_gap;
    }

    minimize_internal_layer_crossings(
        &mut layers,
        &layer_x_info,
        v_gap,
        &sizes,
        &graph.relationships,
        &mut nodes,
    );

    let internal_bounds = nodes
        .values()
        .map(|n| n.rect)
        .reduce(|a, b| a.union(&b))
        .unwrap_or(Rect::new(0.0, 0.0, 400.0, 260.0));

    let boundary = graph.boundary.as_ref().map(|b_path| {
        let label = graph
            .boundary_entity
            .as_ref()
            .map(|e| e.label.clone())
            .unwrap_or_else(|| b_path.leaf_id().to_string());
        let padded = Rect::new(
            internal_bounds.x - 46.0,
            internal_bounds.y - 62.0,
            internal_bounds.width + 92.0,
            internal_bounds.height + 108.0,
        );
        BoundaryFrameLayout {
            path: b_path.clone(),
            label,
            rect: padded,
        }
    });

    let frame_rect = boundary
        .as_ref()
        .map(|b| b.rect)
        .unwrap_or(internal_bounds);

    let mut left_neighbors: Vec<(EntityPath, f32)> = Vec::new();
    let mut right_neighbors: Vec<(EntityPath, f32)> = Vec::new();
    let mid_rank = max_rank as f32 * 0.5;
    for neighbor in &graph.external_context_neighbors {
        let mut inbound_to_internal = 0usize;
        let mut outbound_from_internal = 0usize;
        let mut rank_sum = 0.0f32;
        let mut y_sum = 0.0f32;
        let mut conn_count = 0usize;
        for rel in &graph.relationships {
            if rel.from == neighbor.path && internal_set.contains(&rel.to) {
                inbound_to_internal += 1;
                if let Some(target_node) = nodes.get(&rel.to) {
                    rank_sum += target_node.rank as f32;
                    y_sum += target_node.rect.center().y;
                    conn_count += 1;
                }
            }
            if rel.to == neighbor.path && internal_set.contains(&rel.from) {
                outbound_from_internal += 1;
                if let Some(source_node) = nodes.get(&rel.from) {
                    rank_sum += source_node.rank as f32;
                    y_sum += source_node.rect.center().y;
                    conn_count += 1;
                }
            }
        }
        let avg_rank = if conn_count > 0 {
            rank_sum / conn_count as f32
        } else {
            0.0
        };
        let avg_y = if conn_count > 0 {
            y_sum / conn_count as f32
        } else {
            frame_rect.center().y
        };
        let place_left = if inbound_to_internal > 0 && outbound_from_internal == 0 {
            true
        } else if outbound_from_internal > 0 && inbound_to_internal == 0 {
            false
        } else if max_rank == 0 || conn_count == 0 {
            inbound_to_internal >= outbound_from_internal
        } else {
            avg_rank <= mid_rank
        };
        if place_left {
            left_neighbors.push((neighbor.path.clone(), avg_y));
        } else {
            right_neighbors.push((neighbor.path.clone(), avg_y));
        }
    }
    left_neighbors.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    right_neighbors.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    let mut left_ids: Vec<EntityPath> = left_neighbors.iter().map(|(p, _)| p.clone()).collect();
    let left_targets: Vec<f32> = left_neighbors.iter().map(|(_, y)| *y).collect();
    let mut right_ids: Vec<EntityPath> = right_neighbors.iter().map(|(p, _)| p.clone()).collect();
    let right_targets: Vec<f32> = right_neighbors.iter().map(|(_, y)| *y).collect();

    let perim_gap = v_gap * 0.84;
    let left_set: BTreeSet<EntityPath> = left_ids.iter().cloned().collect();
    let right_set: BTreeSet<EntityPath> = right_ids.iter().cloned().collect();
    let (mut left_edge_count, mut left_max_label_w) = (0usize, 0.0f32);
    let (mut right_edge_count, mut right_max_label_w) = (0usize, 0.0f32);
    for rel in &graph.relationships {
        let touches_left = (left_set.contains(&rel.from) && internal_set.contains(&rel.to))
            || (left_set.contains(&rel.to) && internal_set.contains(&rel.from));
        if touches_left {
            left_edge_count += 1;
            left_max_label_w = left_max_label_w.max(estimate_edge_pill_world_width(rel, metrics));
        }
        let touches_right = (right_set.contains(&rel.from) && internal_set.contains(&rel.to))
            || (right_set.contains(&rel.to) && internal_set.contains(&rel.from));
        if touches_right {
            right_edge_count += 1;
            right_max_label_w = right_max_label_w.max(estimate_edge_pill_world_width(rel, metrics));
        }
    }
    let left_offset = ((188.0_f32).max(left_max_label_w + 26.0)
        + (left_edge_count.saturating_sub(2) as f32 * 16.0).min(72.0))
        .clamp(188.0, 286.0);
    let right_offset = ((188.0_f32).max(right_max_label_w + 26.0)
        + (right_edge_count.saturating_sub(2) as f32 * 16.0).min(72.0))
        .clamp(188.0, 286.0);

    place_perimeter_column(
        &left_ids,
        &left_targets,
        &sizes,
        frame_rect.x - left_offset,
        true,
        frame_rect.center().y,
        perim_gap,
        &mut nodes,
    );
    place_perimeter_column(
        &right_ids,
        &right_targets,
        &sizes,
        frame_rect.right() + right_offset,
        false,
        frame_rect.center().y,
        perim_gap,
        &mut nodes,
    );

    minimize_perimeter_column_crossings(
        &mut left_ids,
        &left_targets,
        &sizes,
        frame_rect.x - left_offset,
        true,
        frame_rect.center().y,
        perim_gap,
        &graph.relationships,
        &mut nodes,
    );
    minimize_perimeter_column_crossings(
        &mut right_ids,
        &right_targets,
        &sizes,
        frame_rect.right() + right_offset,
        false,
        frame_rect.center().y,
        perim_gap,
        &graph.relationships,
        &mut nodes,
    );

    let edges = route_edges(graph, &nodes);

    let mut world_bounds = frame_rect;
    for node in nodes.values() {
        world_bounds = world_bounds.union(&node.rect);
    }
    for edge in &edges {
        let mid = edge.curve.eval_point(0.5);
        world_bounds = world_bounds.union(&Rect::new(mid.x - 16.0, mid.y - 16.0, 32.0, 32.0));
        if !edge.label.is_empty() || edge.protocol.is_some() {
            world_bounds = world_bounds.union(&Rect::new(
                edge.label_anchor.x - 84.0,
                edge.label_anchor.y - 18.0,
                168.0,
                36.0,
            ));
        }
    }
    world_bounds = world_bounds.expand(20.0);

    ScopeLayout {
        boundary,
        nodes,
        edges,
        world_bounds,
    }
}

fn estimate_edge_pill_world_width(
    rel: &c4_model::ProjectedRelationship,
    metrics: &EmbeddedFontMetrics,
) -> f32 {
    let text: String = rel.primary_label.chars().take(24).collect();
    let main_w = if text.is_empty() {
        0.0
    } else {
        metrics.measure_width(&text, 12.0, false, false) * 1.06
    };
    let proto_w = rel
        .primary_protocol
        .as_deref()
        .map(|p| metrics.measure_width(p, 10.6, false, true) + 16.0)
        .unwrap_or(0.0);
    let agg_w = if rel.aggregated_call_count > 1 { 26.0 } else { 0.0 };
    (main_w + proto_w + agg_w + 24.0).clamp(84.0, 236.0)
}

fn place_perimeter_column(
    ids: &[EntityPath],
    target_ys: &[f32],
    sizes: &BTreeMap<EntityPath, (f32, f32)>,
    anchor_x: f32,
    align_right: bool,
    fallback_center_y: f32,
    gap: f32,
    nodes: &mut BTreeMap<EntityPath, NodeCardLayout>,
) {
    if ids.is_empty() {
        return;
    }
    let dims: Vec<(f32, f32)> = ids
        .iter()
        .map(|id| *sizes.get(id).unwrap_or(&(190.0, 76.0)))
        .collect();
    let mut ys: Vec<f32> = ids
        .iter()
        .enumerate()
        .map(|(i, _)| {
            let target = target_ys.get(i).copied().unwrap_or(fallback_center_y);
            target - dims[i].1 * 0.5
        })
        .collect();

    for i in 1..ids.len() {
        let min_y = ys[i - 1] + dims[i - 1].1 + gap;
        if ys[i] < min_y {
            ys[i] = min_y;
        }
    }

    if ids.len() > 1 {
        let mean_target = (0..ids.len())
            .map(|i| target_ys.get(i).copied().unwrap_or(fallback_center_y))
            .sum::<f32>()
            / ids.len() as f32;
        let mean_actual = (0..ids.len())
            .map(|i| ys[i] + dims[i].1 * 0.5)
            .sum::<f32>()
            / ids.len() as f32;
        let shift = mean_actual - mean_target;
        for y in &mut ys {
            *y -= shift;
        }
    }

    for (i, id) in ids.iter().enumerate() {
        let (w, h) = dims[i];
        let x = if align_right { anchor_x - w } else { anchor_x };
        nodes.insert(
            id.clone(),
            NodeCardLayout {
                path: id.clone(),
                rect: Rect::new(x, ys[i], w, h),
                rank: 0,
                is_external_neighbor: true,
            },
        );
    }
}

fn restack_internal_column(
    layer: &[EntityPath],
    rank: usize,
    col_x: f32,
    col_w: f32,
    start_y: f32,
    v_gap: f32,
    sizes: &BTreeMap<EntityPath, (f32, f32)>,
    nodes: &mut BTreeMap<EntityPath, NodeCardLayout>,
) {
    let mut cur_y = start_y;
    for id in layer {
        let (w, h) = *sizes.get(id).unwrap_or(&(200.0, 90.0));
        let x = col_x + (col_w - w) * 0.5;
        nodes.insert(
            id.clone(),
            NodeCardLayout {
                path: id.clone(),
                rect: Rect::new(x, cur_y, w, h),
                rank,
                is_external_neighbor: false,
            },
        );
        cur_y += h + v_gap;
    }
}

fn collect_undirected_chords(
    relationships: &[c4_model::ProjectedRelationship],
    nodes: &BTreeMap<EntityPath, NodeCardLayout>,
) -> Vec<(EntityPath, EntityPath)> {
    let mut unique: BTreeSet<(EntityPath, EntityPath)> = BTreeSet::new();
    for rel in relationships {
        if rel.from == rel.to || !nodes.contains_key(&rel.from) || !nodes.contains_key(&rel.to) {
            continue;
        }
        let pair = if rel.from < rel.to {
            (rel.from.clone(), rel.to.clone())
        } else {
            (rel.to.clone(), rel.from.clone())
        };
        unique.insert(pair);
    }
    unique.into_iter().collect()
}

fn chord_layout_score(
    chords: &[(EntityPath, EntityPath)],
    nodes: &BTreeMap<EntityPath, NodeCardLayout>,
) -> (usize, f32) {
    let segs: Vec<(&EntityPath, &EntityPath, Point, Point)> = chords
        .iter()
        .filter_map(|(u, v)| {
            let nu = nodes.get(u)?;
            let nv = nodes.get(v)?;
            Some((u, v, nu.rect.center(), nv.rect.center()))
        })
        .collect();

    let mut crossings = 0usize;
    let mut total_sq_len = 0.0f32;
    for i in 0..segs.len() {
        let (u1, v1, p1, p2) = segs[i];
        let dx = p2.x - p1.x;
        let dy = p2.y - p1.y;
        total_sq_len += dx * dx + dy * dy;
        for &(u2, v2, q1, q2) in &segs[(i + 1)..] {
            if u1 == u2 || u1 == v2 || v1 == u2 || v1 == v2 {
                continue;
            }
            if segments_strictly_intersect(p1, p2, q1, q2) {
                crossings += 1;
            }
        }
    }
    (crossings, total_sq_len)
}

fn segments_strictly_intersect(a: Point, b: Point, c: Point, d: Point) -> bool {
    let cross = |o: Point, p: Point, q: Point| (p.x - o.x) * (q.y - o.y) - (p.y - o.y) * (q.x - o.x);
    let d1 = cross(a, b, c);
    let d2 = cross(a, b, d);
    let d3 = cross(c, d, a);
    let d4 = cross(c, d, b);
    let eps = 1e-3;
    ((d1 > eps && d2 < -eps) || (d1 < -eps && d2 > eps))
        && ((d3 > eps && d4 < -eps) || (d3 < -eps && d4 > eps))
}

fn is_better_score(candidate: (usize, f32), current: (usize, f32)) -> bool {
    candidate.0 < current.0 || (candidate.0 == current.0 && candidate.1 + 1.0 < current.1)
}

fn minimize_internal_layer_crossings(
    layers: &mut [Vec<EntityPath>],
    layer_x_info: &[(f32, f32, f32)],
    v_gap: f32,
    sizes: &BTreeMap<EntityPath, (f32, f32)>,
    relationships: &[c4_model::ProjectedRelationship],
    nodes: &mut BTreeMap<EntityPath, NodeCardLayout>,
) {
    let chords = collect_undirected_chords(relationships, nodes);
    if chords.len() < 2 {
        return;
    }
    let mut best_score = chord_layout_score(&chords, nodes);
    for _ in 0..6 {
        let mut improved = false;
        for rank in 0..layers.len() {
            let len = layers[rank].len();
            if len < 2 {
                continue;
            }
            let (col_x, col_w, start_y) = layer_x_info[rank];
            for i in 0..len {
                for j in (i + 1)..len {
                    layers[rank].swap(i, j);
                    restack_internal_column(
                        &layers[rank],
                        rank,
                        col_x,
                        col_w,
                        start_y,
                        v_gap,
                        sizes,
                        nodes,
                    );
                    let score = chord_layout_score(&chords, nodes);
                    if is_better_score(score, best_score) {
                        best_score = score;
                        improved = true;
                    } else {
                        layers[rank].swap(i, j);
                        restack_internal_column(
                            &layers[rank],
                            rank,
                            col_x,
                            col_w,
                            start_y,
                            v_gap,
                            sizes,
                            nodes,
                        );
                    }
                }
            }
        }
        if !improved {
            break;
        }
    }
}

fn minimize_perimeter_column_crossings(
    ids: &mut [EntityPath],
    target_ys: &[f32],
    sizes: &BTreeMap<EntityPath, (f32, f32)>,
    anchor_x: f32,
    align_right: bool,
    center_y: f32,
    gap: f32,
    relationships: &[c4_model::ProjectedRelationship],
    nodes: &mut BTreeMap<EntityPath, NodeCardLayout>,
) {
    if ids.len() < 2 {
        return;
    }
    let chords = collect_undirected_chords(relationships, nodes);
    if chords.len() < 2 {
        return;
    }
    let mut best_score = chord_layout_score(&chords, nodes);
    for _ in 0..4 {
        let mut improved = false;
        for i in 0..ids.len() {
            for j in (i + 1)..ids.len() {
                ids.swap(i, j);
                place_perimeter_column(
                    ids,
                    target_ys,
                    sizes,
                    anchor_x,
                    align_right,
                    center_y,
                    gap,
                    nodes,
                );
                let score = chord_layout_score(&chords, nodes);
                if is_better_score(score, best_score) {
                    best_score = score;
                    improved = true;
                } else {
                    ids.swap(i, j);
                    place_perimeter_column(
                        ids,
                        target_ys,
                        sizes,
                        anchor_x,
                        align_right,
                        center_y,
                        gap,
                        nodes,
                    );
                }
            }
        }
        if !improved {
            break;
        }
    }
}

fn assign_acyclic_ranks(
    ids: &[EntityPath],
    outgoing: &BTreeMap<EntityPath, Vec<EntityPath>>,
    incoming: &BTreeMap<EntityPath, Vec<EntityPath>>,
) -> BTreeMap<EntityPath, usize> {
    let mut remaining: BTreeSet<EntityPath> = ids.iter().cloned().collect();
    let mut left_order: Vec<EntityPath> = Vec::with_capacity(ids.len());
    let mut right_order: Vec<EntityPath> = Vec::with_capacity(ids.len());
    let mut placed_left: BTreeSet<EntityPath> = BTreeSet::new();
    let mut placed_right: BTreeSet<EntityPath> = BTreeSet::new();

    while !remaining.is_empty() {
        let mut peeled = true;
        while peeled {
            peeled = false;
            let sources: Vec<EntityPath> = ids
                .iter()
                .filter(|id| remaining.contains(*id))
                .filter(|id| {
                    incoming
                        .get(*id)
                        .map(|list| list.iter().all(|p| !remaining.contains(p)))
                        .unwrap_or(true)
                })
                .cloned()
                .collect();
            for src in sources {
                remaining.remove(&src);
                placed_left.insert(src.clone());
                left_order.push(src);
                peeled = true;
            }

            let sinks: Vec<EntityPath> = ids
                .iter()
                .filter(|id| remaining.contains(*id))
                .filter(|id| {
                    outgoing
                        .get(*id)
                        .map(|list| list.iter().all(|n| !remaining.contains(n)))
                        .unwrap_or(true)
                })
                .cloned()
                .collect();
            for sink in sinks {
                remaining.remove(&sink);
                placed_right.insert(sink.clone());
                right_order.push(sink);
                peeled = true;
            }
        }

        if remaining.is_empty() {
            break;
        }

        let chosen = ids
            .iter()
            .enumerate()
            .filter(|(_, id)| remaining.contains(*id))
            .max_by(|(idx_a, a), (idx_b, b)| {
                let score = |id: &EntityPath| -> (isize, usize, isize) {
                    let rem_out = outgoing
                        .get(id)
                        .map(|list| list.iter().filter(|n| remaining.contains(*n)).count())
                        .unwrap_or(0) as isize;
                    let rem_in = incoming
                        .get(id)
                        .map(|list| list.iter().filter(|p| remaining.contains(*p)).count())
                        .unwrap_or(0) as isize;
                    let pred_placed = incoming
                        .get(id)
                        .map(|list| list.iter().filter(|p| placed_left.contains(*p)).count())
                        .unwrap_or(0);
                    let succ_placed = outgoing
                        .get(id)
                        .map(|list| list.iter().filter(|n| placed_right.contains(*n)).count())
                        .unwrap_or(0) as isize;
                    (rem_out - rem_in, pred_placed, -succ_placed)
                };
                score(a)
                    .cmp(&score(b))
                    .then_with(|| idx_b.cmp(idx_a))
            })
            .map(|(_, id)| id.clone());

        if let Some(node) = chosen {
            remaining.remove(&node);
            placed_left.insert(node.clone());
            left_order.push(node);
        } else {
            break;
        }
    }

    left_order.extend(right_order.into_iter().rev());

    let pos: BTreeMap<EntityPath, usize> = left_order
        .iter()
        .enumerate()
        .map(|(i, id)| (id.clone(), i))
        .collect();

    let mut ranks: BTreeMap<EntityPath, usize> = ids.iter().map(|id| (id.clone(), 0)).collect();
    for u in &left_order {
        let u_pos = pos[u];
        let u_rank = ranks[u];
        if let Some(neighbors) = outgoing.get(u) {
            for v in neighbors {
                if pos.get(v).copied().unwrap_or(0) > u_pos {
                    let entry = ranks.entry(v.clone()).or_insert(0);
                    *entry = (*entry).max(u_rank + 1);
                }
            }
        }
    }

    for u in &left_order {
        let orig_in_deg = incoming.get(u).map(|list| list.len()).unwrap_or(0);
        if orig_in_deg > 0 {
            continue;
        }
        let u_pos = pos[u];
        let min_target_rank = outgoing
            .get(u)
            .into_iter()
            .flatten()
            .filter(|v| pos.get(*v).copied().unwrap_or(0) > u_pos)
            .filter_map(|v| ranks.get(v).copied())
            .min();
        if let Some(min_rank) = min_target_rank {
            if min_rank > 0 {
                ranks.insert(u.clone(), min_rank - 1);
            }
        }
    }

    ranks
}

fn barycenter(
    neighbors: Option<&Vec<EntityPath>>,
    positions: &BTreeMap<EntityPath, f32>,
    fallback_pos: f32,
) -> f32 {
    let Some(list) = neighbors else {
        return fallback_pos;
    };
    let mut sum = 0.0f32;
    let mut count = 0usize;
    for n in list {
        if let Some(&pos) = positions.get(n) {
            sum += pos;
            count += 1;
        }
    }
    if count == 0 {
        fallback_pos
    } else {
        sum / count as f32
    }
}
