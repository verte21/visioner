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
        sizes.insert(
            entity.path.clone(),
            metrics.measure_card_dimensions(entity, false),
        );
    }
    for neighbor in &graph.external_context_neighbors {
        sizes.insert(
            neighbor.path.clone(),
            metrics.measure_card_dimensions(neighbor, true),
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

    let ranks = assign_acyclic_ranks(&internal_ids, &outgoing, &incoming);
    let max_rank = ranks.values().copied().max().unwrap_or(0);
    let mut layers: Vec<Vec<EntityPath>> = vec![Vec::new(); max_rank + 1];
    for id in &internal_ids {
        let r = *ranks.get(id).unwrap_or(&0);
        layers[r].push(id.clone());
    }

    for _ in 0..4 {
        for r in 1..layers.len() {
            let prev_positions: BTreeMap<EntityPath, f32> = layers[r - 1]
                .iter()
                .enumerate()
                .map(|(i, id)| (id.clone(), i as f32))
                .collect();
            layers[r].sort_by(|a, b| {
                let ba = barycenter(incoming.get(a), &prev_positions);
                let bb = barycenter(incoming.get(b), &prev_positions);
                ba.partial_cmp(&bb).unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        for r in (0..layers.len().saturating_sub(1)).rev() {
            let next_positions: BTreeMap<EntityPath, f32> = layers[r + 1]
                .iter()
                .enumerate()
                .map(|(i, id)| (id.clone(), i as f32))
                .collect();
            layers[r].sort_by(|a, b| {
                let ba = barycenter(outgoing.get(a), &next_positions);
                let bb = barycenter(outgoing.get(b), &next_positions);
                ba.partial_cmp(&bb).unwrap_or(std::cmp::Ordering::Equal)
            });
        }
    }

    let h_gap = 96.0f32;
    let v_gap = 72.0f32;
    let mut nodes: BTreeMap<EntityPath, NodeCardLayout> = BTreeMap::new();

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
    for (rank, layer) in layers.iter().enumerate() {
        let col_w = layer_widths[rank];
        let col_h = layer_heights[rank];
        let mut cur_y = (max_layer_h - col_h) * 0.5;
        for id in layer {
            let (w, h) = *sizes.get(id).unwrap_or(&(200.0, 90.0));
            let x = cur_x + (col_w - w) * 0.5;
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
        cur_x += col_w + h_gap;
    }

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
            internal_bounds.x - 44.0,
            internal_bounds.y - 56.0,
            internal_bounds.width + 88.0,
            internal_bounds.height + 100.0,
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

    let mut left_neighbors = Vec::new();
    let mut right_neighbors = Vec::new();
    for neighbor in &graph.external_context_neighbors {
        let mut inbound_to_internal = 0usize;
        let mut outbound_from_internal = 0usize;
        for rel in &graph.relationships {
            if rel.from == neighbor.path && internal_set.contains(&rel.to) {
                inbound_to_internal += 1;
            }
            if rel.to == neighbor.path && internal_set.contains(&rel.from) {
                outbound_from_internal += 1;
            }
        }
        if inbound_to_internal >= outbound_from_internal {
            left_neighbors.push(neighbor.path.clone());
        } else {
            right_neighbors.push(neighbor.path.clone());
        }
    }

    place_perimeter_column(
        &left_neighbors,
        &sizes,
        frame_rect.x - 96.0,
        true,
        frame_rect.center().y,
        v_gap * 0.8,
        &mut nodes,
    );
    place_perimeter_column(
        &right_neighbors,
        &sizes,
        frame_rect.right() + 96.0,
        false,
        frame_rect.center().y,
        v_gap * 0.8,
        &mut nodes,
    );

    let edges = route_edges(graph, &nodes);

    let mut world_bounds = frame_rect;
    for node in nodes.values() {
        world_bounds = world_bounds.union(&node.rect);
    }
    world_bounds = world_bounds.expand(64.0);

    ScopeLayout {
        boundary,
        nodes,
        edges,
        world_bounds,
    }
}

fn place_perimeter_column(
    ids: &[EntityPath],
    sizes: &BTreeMap<EntityPath, (f32, f32)>,
    anchor_x: f32,
    align_right: bool,
    center_y: f32,
    gap: f32,
    nodes: &mut BTreeMap<EntityPath, NodeCardLayout>,
) {
    if ids.is_empty() {
        return;
    }
    let total_h: f32 = ids
        .iter()
        .map(|id| sizes.get(id).map(|s| s.1).unwrap_or(76.0))
        .sum::<f32>()
        + ids.len().saturating_sub(1) as f32 * gap;
    let mut cur_y = center_y - total_h * 0.5;
    for id in ids {
        let (w, h) = *sizes.get(id).unwrap_or(&(190.0, 76.0));
        let x = if align_right { anchor_x - w } else { anchor_x };
        nodes.insert(
            id.clone(),
            NodeCardLayout {
                path: id.clone(),
                rect: Rect::new(x, cur_y, w, h),
                rank: 0,
                is_external_neighbor: true,
            },
        );
        cur_y += h + gap;
    }
}

fn assign_acyclic_ranks(
    ids: &[EntityPath],
    outgoing: &BTreeMap<EntityPath, Vec<EntityPath>>,
    incoming: &BTreeMap<EntityPath, Vec<EntityPath>>,
) -> BTreeMap<EntityPath, usize> {
    let mut in_degree: BTreeMap<EntityPath, usize> = ids
        .iter()
        .map(|id| (id.clone(), incoming.get(id).map(|v| v.len()).unwrap_or(0)))
        .collect();
    let mut ranks: BTreeMap<EntityPath, usize> = ids.iter().map(|id| (id.clone(), 0)).collect();
    let mut visited = BTreeSet::new();
    let mut queue: Vec<EntityPath> = ids
        .iter()
        .filter(|id| *in_degree.get(*id).unwrap_or(&0) == 0)
        .cloned()
        .collect();

    while visited.len() < ids.len() {
        if queue.is_empty() {
            if let Some(next_unvisited) = ids.iter().find(|id| !visited.contains(*id)) {
                queue.push(next_unvisited.clone());
            } else {
                break;
            }
        }
        let u = queue.remove(0);
        if !visited.insert(u.clone()) {
            continue;
        }
        let u_rank = *ranks.get(&u).unwrap_or(&0);
        if let Some(neighbors) = outgoing.get(&u) {
            for v in neighbors {
                if !visited.contains(v) {
                    let entry = ranks.entry(v.clone()).or_insert(0);
                    *entry = (*entry).max(u_rank + 1);
                    if let Some(deg) = in_degree.get_mut(v) {
                        *deg = deg.saturating_sub(1);
                        if *deg == 0 {
                            queue.push(v.clone());
                        }
                    }
                }
            }
        }
    }
    ranks
}

fn barycenter(neighbors: Option<&Vec<EntityPath>>, positions: &BTreeMap<EntityPath, f32>) -> f32 {
    let Some(list) = neighbors else {
        return 0.0;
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
        0.0
    } else {
        sum / count as f32
    }
}
