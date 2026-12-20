use std::collections::{BTreeMap, BTreeSet};

use c4_model::{EntityPath, ProjectedScopeGraph};
use serde::{Deserialize, Serialize};

use crate::sugiyama::{NodeCardLayout, Point, Rect};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CubicBezierCurve {
    pub p0: Point,
    pub p1: Point,
    pub p2: Point,
    pub p3: Point,
}

impl CubicBezierCurve {
    pub fn eval_point(&self, t: f32) -> Point {
        let t = t.clamp(0.0, 1.0);
        let u = 1.0 - t;
        let tt = t * t;
        let uu = u * u;
        let uuu = uu * u;
        let ttt = tt * t;
        Point::new(
            uuu * self.p0.x
                + 3.0 * uu * t * self.p1.x
                + 3.0 * u * tt * self.p2.x
                + ttt * self.p3.x,
            uuu * self.p0.y
                + 3.0 * uu * t * self.p1.y
                + 3.0 * u * tt * self.p2.y
                + ttt * self.p3.y,
        )
    }

    pub fn eval_tangent(&self, t: f32) -> Point {
        let t = t.clamp(0.0, 1.0);
        let u = 1.0 - t;
        let dx = 3.0 * u * u * (self.p1.x - self.p0.x)
            + 6.0 * u * t * (self.p2.x - self.p1.x)
            + 3.0 * t * t * (self.p3.x - self.p2.x);
        let dy = 3.0 * u * u * (self.p1.y - self.p0.y)
            + 6.0 * u * t * (self.p2.y - self.p1.y)
            + 3.0 * t * t * (self.p3.y - self.p2.y);
        let len = (dx * dx + dy * dy).sqrt().max(1e-4);
        Point::new(dx / len, dy / len)
    }

    pub fn lerp(&self, other: &Self, alpha: f32) -> Self {
        let a = alpha.clamp(0.0, 1.0);
        let lerp_pt = |p: Point, q: Point| Point::new(p.x + (q.x - p.x) * a, p.y + (q.y - p.y) * a);
        Self {
            p0: lerp_pt(self.p0, other.p0),
            p1: lerp_pt(self.p1, other.p1),
            p2: lerp_pt(self.p2, other.p2),
            p3: lerp_pt(self.p3, other.p3),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoutedEdgeLayout {
    pub from: EntityPath,
    pub to: EntityPath,
    pub label: String,
    pub protocol: Option<String>,
    pub aggregated_call_count: usize,
    pub curve: CubicBezierCurve,
    pub label_anchor: Point,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum PortSide {
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Debug, Clone, Copy)]
struct EdgeRouteMeta {
    src_side: PortSide,
    dst_side: PortSide,
    src_idx: usize,
    src_total: usize,
    dst_idx: usize,
    dst_total: usize,
    is_reciprocal: bool,
    lane_bias: f32,
}

impl EdgeRouteMeta {
    fn has_adjacent_port_in_bow_direction(&self) -> bool {
        let src_bounded = (self.lane_bias < 0.0 && self.src_idx > 0)
            || (self.lane_bias > 0.0 && self.src_idx + 1 < self.src_total);
        let dst_bounded = (self.lane_bias < 0.0 && self.dst_idx > 0)
            || (self.lane_bias > 0.0 && self.dst_idx + 1 < self.dst_total);
        src_bounded || dst_bounded
    }
}

pub fn route_edges(
    graph: &ProjectedScopeGraph,
    nodes: &BTreeMap<EntityPath, NodeCardLayout>,
) -> Vec<RoutedEdgeLayout> {
    let directed_pairs: BTreeSet<(EntityPath, EntityPath)> = graph
        .relationships
        .iter()
        .map(|rel| (rel.from.clone(), rel.to.clone()))
        .collect();

    let mut edge_sides: Vec<(PortSide, PortSide, bool, f32)> =
        Vec::with_capacity(graph.relationships.len());
    let mut port_entries: BTreeMap<(EntityPath, PortSide), Vec<(usize, bool, f32)>> = BTreeMap::new();

    for (edge_idx, rel) in graph.relationships.iter().enumerate() {
        if rel.from == rel.to {
            edge_sides.push((PortSide::Right, PortSide::Left, false, 0.0));
            continue;
        }
        let is_reciprocal = directed_pairs.contains(&(rel.to.clone(), rel.from.clone()));
        let (src_side, dst_side, lane_bias) = match (nodes.get(&rel.from), nodes.get(&rel.to)) {
            (Some(src), Some(dst)) => {
                let (s_side, d_side) = choose_port_sides(&src.rect, &dst.rect);
                let bias = if is_reciprocal {
                    let sc = src.rect.center();
                    let dc = dst.rect.center();
                    let is_left_to_right =
                        sc.x < dc.x - 1.0 || ((sc.x - dc.x).abs() <= 1.0 && sc.y <= dc.y);
                    if is_left_to_right { -1.0f32 } else { 1.0f32 }
                } else {
                    0.0f32
                };
                let (trial_curve, trial_first, trial_second) = if is_reciprocal && rel.to < rel.from {
                    (
                        build_smooth_curve(
                            port_point(&dst.rect, d_side, 0, 1),
                            d_side,
                            port_point(&src.rect, s_side, 0, 1),
                            s_side,
                        ),
                        &rel.to,
                        &rel.from,
                    )
                } else {
                    (
                        build_smooth_curve(
                            port_point(&src.rect, s_side, 0, 1),
                            s_side,
                            port_point(&dst.rect, d_side, 0, 1),
                            d_side,
                        ),
                        &rel.from,
                        &rel.to,
                    )
                };
                let trial_deflect = compute_obstacle_deflection(
                    &trial_curve,
                    trial_first,
                    trial_second,
                    nodes,
                    if is_reciprocal { 54.0 } else { 26.0 },
                );
                let deflect_along_side = match s_side {
                    PortSide::Left | PortSide::Right => trial_deflect.y * 0.65,
                    PortSide::Top | PortSide::Bottom => trial_deflect.x * 0.65,
                };
                let src_sort =
                    sort_key_for_side(dst.rect.center(), s_side) + bias * 44.0 + deflect_along_side;
                let dst_sort =
                    sort_key_for_side(src.rect.center(), d_side) + bias * 44.0 + deflect_along_side;
                port_entries
                    .entry((rel.from.clone(), s_side))
                    .or_default()
                    .push((edge_idx, true, src_sort));
                port_entries
                    .entry((rel.to.clone(), d_side))
                    .or_default()
                    .push((edge_idx, false, dst_sort));
                (s_side, d_side, bias)
            }
            _ => (PortSide::Right, PortSide::Left, 0.0),
        };
        edge_sides.push((src_side, dst_side, is_reciprocal, lane_bias));
    }

    let mut assigned_ports: BTreeMap<(usize, bool), (usize, usize)> = BTreeMap::new();
    for entries in port_entries.values_mut() {
        entries.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal));
        let total = entries.len();
        for (slot, &(edge_idx, is_src, _)) in entries.iter().enumerate() {
            assigned_ports.insert((edge_idx, is_src), (slot, total));
        }
    }

    let mut routed = Vec::with_capacity(graph.relationships.len());
    let mut routed_meta: Vec<EdgeRouteMeta> = Vec::with_capacity(graph.relationships.len());
    let mut base_anchors: Vec<f32> = Vec::with_capacity(graph.relationships.len());

    for (edge_idx, (rel, (src_side, dst_side, is_reciprocal, lane_bias))) in
        graph.relationships.iter().zip(edge_sides.into_iter()).enumerate()
    {
        if rel.from == rel.to {
            continue;
        }
        let (Some(src), Some(dst)) = (nodes.get(&rel.from), nodes.get(&rel.to)) else {
            continue;
        };
        let (src_idx, src_total) = *assigned_ports.get(&(edge_idx, true)).unwrap_or(&(0, 1));
        let (dst_idx, dst_total) = *assigned_ports.get(&(edge_idx, false)).unwrap_or(&(0, 1));

        let p0 = port_point(&src.rect, src_side, src_idx, src_total);
        let p3 = port_point(&dst.rect, dst_side, dst_idx, dst_total);

        let meta = EdgeRouteMeta {
            src_side,
            dst_side,
            src_idx,
            src_total,
            dst_idx,
            dst_total,
            is_reciprocal,
            lane_bias,
        };
        let curve = build_routed_curve(p0, p3, &meta, &rel.from, &rel.to, nodes);

        let anchor_t = if is_reciprocal { 0.41 } else { 0.50 };
        let label_anchor = curve.eval_point(anchor_t);
        base_anchors.push(anchor_t);
        routed_meta.push(meta);
        routed.push(RoutedEdgeLayout {
            from: rel.from.clone(),
            to: rel.to.clone(),
            label: rel.primary_label.clone(),
            protocol: rel.primary_protocol.clone(),
            aggregated_call_count: rel.aggregated_call_count,
            curve,
            label_anchor,
        });
    }

    uncross_shared_side_ports(&mut routed, &routed_meta, nodes);
    separate_nearby_curves(&mut routed);
    for (idx, edge) in routed.iter_mut().enumerate() {
        let t = base_anchors.get(idx).copied().unwrap_or(0.5);
        let pt = edge.curve.eval_point(t);
        if let Some(meta) = routed_meta.get(idx)
            && meta.is_reciprocal
        {
            let tan = edge.curve.eval_tangent(t);
            let normal = Point::new(-tan.y, tan.x);
            let mag = if meta.has_adjacent_port_in_bow_direction() {
                6.0
            } else {
                11.0
            };
            let offset = meta.lane_bias * mag;
            edge.label_anchor = Point::new(pt.x + normal.x * offset, pt.y + normal.y * offset);
        } else {
            edge.label_anchor = pt;
        }
    }
    deoverlap_edge_labels(&mut routed, &base_anchors, nodes);
    routed
}

fn build_routed_curve(
    p0: Point,
    p3: Point,
    meta: &EdgeRouteMeta,
    from: &EntityPath,
    to: &EntityPath,
    nodes: &BTreeMap<EntityPath, NodeCardLayout>,
) -> CubicBezierCurve {
    let mut curve = build_smooth_curve(p0, meta.src_side, p3, meta.dst_side);
    if !meta.is_reciprocal {
        if meta.src_total > 1 {
            let fan = (meta.src_idx as f32 - (meta.src_total - 1) as f32 * 0.5) * 14.0;
            apply_side_fan(&mut curve.p1, meta.src_side, fan);
        }
        if meta.dst_total > 1 {
            let fan = (meta.dst_idx as f32 - (meta.dst_total - 1) as f32 * 0.5) * 14.0;
            apply_side_fan(&mut curve.p2, meta.dst_side, fan);
        }
        deflect_around_obstacles(&mut curve, from, to, nodes);
    } else {
        let shared_deflect = if let (Some(src), Some(dst)) = (nodes.get(from), nodes.get(to)) {
            let (canon_curve, first_id, second_id) = if from < to {
                (
                    build_smooth_curve(
                        port_point(&src.rect, meta.src_side, 0, 1),
                        meta.src_side,
                        port_point(&dst.rect, meta.dst_side, 0, 1),
                        meta.dst_side,
                    ),
                    from,
                    to,
                )
            } else {
                (
                    build_smooth_curve(
                        port_point(&dst.rect, meta.dst_side, 0, 1),
                        meta.dst_side,
                        port_point(&src.rect, meta.src_side, 0, 1),
                        meta.src_side,
                    ),
                    to,
                    from,
                )
            };
            compute_obstacle_deflection(&canon_curve, first_id, second_id, nodes, 54.0)
        } else {
            Point::new(0.0, 0.0)
        };

        let bounded = meta.has_adjacent_port_in_bow_direction();
        if shared_deflect.x.abs() > 0.5 || shared_deflect.y.abs() > 0.5 {
            curve.p1.x += shared_deflect.x;
            curve.p1.y += shared_deflect.y;
            curve.p2.x += shared_deflect.x;
            curve.p2.y += shared_deflect.y;
            let parallel_sep = meta.lane_bias * if bounded { 12.0 } else { 26.0 };
            match meta.src_side {
                PortSide::Left | PortSide::Right => {
                    curve.p1.y += parallel_sep;
                    curve.p2.y += parallel_sep;
                }
                PortSide::Top | PortSide::Bottom => {
                    curve.p1.x += parallel_sep;
                    curve.p2.x += parallel_sep;
                }
            }
        } else {
            let bow = meta.lane_bias * if bounded { 12.0 } else { 48.0 };
            match meta.src_side {
                PortSide::Left | PortSide::Right => {
                    curve.p1.y += bow;
                    curve.p2.y += bow;
                }
                PortSide::Top | PortSide::Bottom => {
                    curve.p1.x += bow;
                    curve.p2.x += bow;
                }
            }
            deflect_around_obstacles(&mut curve, from, to, nodes);
        }
    }

    curve
}

fn uncross_shared_side_ports(
    routed: &mut [RoutedEdgeLayout],
    metas: &[EdgeRouteMeta],
    nodes: &BTreeMap<EntityPath, NodeCardLayout>,
) {
    if count_curve_intersections(routed) == 0 {
        return;
    }

    let mut side_groups: BTreeMap<(EntityPath, PortSide), Vec<(usize, bool)>> = BTreeMap::new();
    for (idx, (edge, meta)) in routed.iter().zip(metas.iter()).enumerate() {
        side_groups
            .entry((edge.from.clone(), meta.src_side))
            .or_default()
            .push((idx, true));
        side_groups
            .entry((edge.to.clone(), meta.dst_side))
            .or_default()
            .push((idx, false));
    }

    let groups: Vec<Vec<(usize, bool)>> = side_groups
        .into_values()
        .filter(|g| g.len() >= 2)
        .collect();

    let mut metas = metas.to_vec();
    for _ in 0..4 {
        let mut improved = false;
        for group in &groups {
            for a_i in 0..group.len() {
                for b_i in (a_i + 1)..group.len() {
                    let (ea, is_src_a) = group[a_i];
                    let (eb, is_src_b) = group[b_i];
                    if ea == eb
                        || (routed[ea].from == routed[eb].to && routed[ea].to == routed[eb].from)
                    {
                        continue;
                    }
                    if edge_pair_intersections(&routed[ea], &routed[eb]) == 0 {
                        continue;
                    }
                    let before = count_intersections_involving(routed, ea, eb);
                    let old_a = routed[ea].curve;
                    let old_b = routed[eb].curve;
                    let old_meta_a = metas[ea];
                    let old_meta_b = metas[eb];

                    let port_a = if is_src_a { old_a.p0 } else { old_a.p3 };
                    let port_b = if is_src_b { old_b.p0 } else { old_b.p3 };

                    let (new_a_p0, new_a_p3) = if is_src_a {
                        (port_b, old_a.p3)
                    } else {
                        (old_a.p0, port_b)
                    };
                    let (new_b_p0, new_b_p3) = if is_src_b {
                        (port_a, old_b.p3)
                    } else {
                        (old_b.p0, port_a)
                    };

                    let slot_a = if is_src_a { old_meta_a.src_idx } else { old_meta_a.dst_idx };
                    let slot_b = if is_src_b { old_meta_b.src_idx } else { old_meta_b.dst_idx };
                    if is_src_a {
                        metas[ea].src_idx = slot_b;
                    } else {
                        metas[ea].dst_idx = slot_b;
                    }
                    if is_src_b {
                        metas[eb].src_idx = slot_a;
                    } else {
                        metas[eb].dst_idx = slot_a;
                    }

                    routed[ea].curve = build_routed_curve(
                        new_a_p0,
                        new_a_p3,
                        &metas[ea],
                        &routed[ea].from,
                        &routed[ea].to,
                        nodes,
                    );
                    routed[eb].curve = build_routed_curve(
                        new_b_p0,
                        new_b_p3,
                        &metas[eb],
                        &routed[eb].from,
                        &routed[eb].to,
                        nodes,
                    );

                    let after = count_intersections_involving(routed, ea, eb);
                    if after < before {
                        improved = true;
                    } else {
                        routed[ea].curve = old_a;
                        routed[eb].curve = old_b;
                        metas[ea] = old_meta_a;
                        metas[eb] = old_meta_b;
                    }
                }
            }
        }
        if !improved || count_curve_intersections(routed) == 0 {
            break;
        }
    }
}

pub fn count_curve_intersections(edges: &[RoutedEdgeLayout]) -> usize {
    let mut total = 0usize;
    for i in 0..edges.len() {
        for j in (i + 1)..edges.len() {
            total += edge_pair_intersections(&edges[i], &edges[j]);
        }
    }
    total
}

fn count_intersections_involving(edges: &[RoutedEdgeLayout], i: usize, j: usize) -> usize {
    let mut total = 0usize;
    for k in 0..edges.len() {
        if k != i {
            total += edge_pair_intersections(&edges[i], &edges[k]);
        }
        if k != j && k != i {
            total += edge_pair_intersections(&edges[j], &edges[k]);
        }
    }
    total
}

fn edge_pair_intersections(a: &RoutedEdgeLayout, b: &RoutedEdgeLayout) -> usize {
    const STEPS: usize = 14;
    let shares_endpoint =
        a.from == b.from || a.from == b.to || a.to == b.from || a.to == b.to;

    let mut pts_a = [Point::new(0.0, 0.0); STEPS + 1];
    let mut pts_b = [Point::new(0.0, 0.0); STEPS + 1];
    for s in 0..=STEPS {
        let t = s as f32 / STEPS as f32;
        pts_a[s] = a.curve.eval_point(t);
        pts_b[s] = b.curve.eval_point(t);
    }

    let mut count = 0usize;
    for sa in 0..STEPS {
        let ta0 = sa as f32 / STEPS as f32;
        let ta1 = (sa + 1) as f32 / STEPS as f32;
        for sb in 0..STEPS {
            let tb0 = sb as f32 / STEPS as f32;
            let tb1 = (sb + 1) as f32 / STEPS as f32;
            if let Some((u, v)) =
                segment_intersection_params(pts_a[sa], pts_a[sa + 1], pts_b[sb], pts_b[sb + 1])
            {
                let ta = ta0 + u * (ta1 - ta0);
                let tb = tb0 + v * (tb1 - tb0);
                if shares_endpoint && (ta < 0.01 || ta > 0.99 || tb < 0.01 || tb > 0.99) {
                    continue;
                }
                count += 1;
            }
        }
    }
    count
}

fn segment_intersection_params(a1: Point, a2: Point, b1: Point, b2: Point) -> Option<(f32, f32)> {
    let rx = a2.x - a1.x;
    let ry = a2.y - a1.y;
    let sx = b2.x - b1.x;
    let sy = b2.y - b1.y;
    let denom = rx * sy - ry * sx;
    if denom.abs() < 1e-4 {
        return None;
    }
    let qpx = b1.x - a1.x;
    let qpy = b1.y - a1.y;
    let u = (qpx * sy - qpy * sx) / denom;
    let v = (qpx * ry - qpy * rx) / denom;
    if u > 0.001 && u < 0.999 && v > 0.001 && v < 0.999 {
        Some((u, v))
    } else {
        None
    }
}

fn apply_side_fan(pt: &mut Point, side: PortSide, fan: f32) {
    match side {
        PortSide::Left | PortSide::Right => pt.y += fan,
        PortSide::Top | PortSide::Bottom => pt.x += fan,
    }
}

fn separate_nearby_curves(routed: &mut [RoutedEdgeLayout]) {
    const SAMPLES: [f32; 3] = [0.35, 0.50, 0.65];
    let len = routed.len();
    for _ in 0..10 {
        let mut moved = false;
        for i in 0..len {
            for j in (i + 1)..len {
                let mut min_dist = f32::MAX;
                let mut best_t = 0.5f32;
                let mut best_pi = Point::new(0.0, 0.0);
                let mut best_pj = Point::new(0.0, 0.0);

                for &t in &SAMPLES {
                    let pi = routed[i].curve.eval_point(t);
                    let pj = routed[j].curve.eval_point(t);
                    let d = ((pj.x - pi.x).powi(2) + (pj.y - pi.y).powi(2)).sqrt();
                    if d < min_dist {
                        min_dist = d;
                        best_t = t;
                        best_pi = pi;
                        best_pj = pj;
                    }
                }

                let ti = routed[i].curve.eval_tangent(best_t);
                let tj = routed[j].curve.eval_tangent(best_t);
                let tan_dot = (ti.x * tj.x + ti.y * tj.y).abs();

                if (min_dist < 46.0 && tan_dot > 0.35) || min_dist < 30.0 {
                    let before_crossings = count_intersections_involving(routed, i, j);
                    let old_i = routed[i].curve;
                    let old_j = routed[j].curve;

                    let (sep_x, sep_y) = if min_dist > 1.0 {
                        ((best_pj.x - best_pi.x) / min_dist, (best_pj.y - best_pi.y) / min_dist)
                    } else {
                        (-ti.y, ti.x)
                    };
                    let push = (46.0 - min_dist).max(4.0) * 0.45;
                    routed[i].curve.p1.x -= sep_x * push;
                    routed[i].curve.p1.y -= sep_y * push;
                    routed[i].curve.p2.x -= sep_x * push;
                    routed[i].curve.p2.y -= sep_y * push;
                    routed[j].curve.p1.x += sep_x * push;
                    routed[j].curve.p1.y += sep_y * push;
                    routed[j].curve.p2.x += sep_x * push;
                    routed[j].curve.p2.y += sep_y * push;

                    let after_crossings = count_intersections_involving(routed, i, j);
                    if after_crossings <= before_crossings {
                        moved = true;
                    } else {
                        routed[i].curve = old_i;
                        routed[j].curve = old_j;
                    }
                }
            }
        }
        if !moved {
            break;
        }
    }
}

fn sort_key_for_side(other_center: Point, side: PortSide) -> f32 {
    match side {
        PortSide::Left | PortSide::Right => other_center.y,
        PortSide::Top | PortSide::Bottom => other_center.x,
    }
}

fn compute_obstacle_deflection(
    base_curve: &CubicBezierCurve,
    from: &EntityPath,
    to: &EntityPath,
    nodes: &BTreeMap<EntityPath, NodeCardLayout>,
    pad: f32,
) -> Point {
    const SAMPLES: [f32; 5] = [0.22, 0.36, 0.50, 0.64, 0.78];
    let mut c = *base_curve;
    let is_vertical = (base_curve.p3.y - base_curve.p0.y).abs()
        > (base_curve.p3.x - base_curve.p0.x).abs() * 1.35;
    for _ in 0..3 {
        let mut adjusted = false;
        for (other_id, other_layout) in nodes {
            if other_id == from || other_id == to {
                continue;
            }
            let padded = other_layout.rect.expand(pad);
            let hit = SAMPLES
                .iter()
                .map(|&t| c.eval_point(t))
                .find(|&pt| padded.contains(pt));
            if let Some(pt) = hit {
                if is_vertical {
                    let left_dist = (pt.x - padded.x).abs();
                    let right_dist = (padded.right() - pt.x).abs();
                    let target_x = if left_dist <= right_dist {
                        padded.x - 44.0
                    } else {
                        padded.right() + 44.0
                    };
                    let dx = target_x - pt.x;
                    c.p1.x += dx * 0.9;
                    c.p2.x += dx * 0.9;
                } else {
                    let above_dist = (pt.y - padded.y).abs();
                    let below_dist = (padded.bottom() - pt.y).abs();
                    let target_y = if above_dist <= below_dist {
                        padded.y - 44.0
                    } else {
                        padded.bottom() + 44.0
                    };
                    let dy = target_y - pt.y;
                    c.p1.y += dy * 0.9;
                    c.p2.y += dy * 0.9;
                }
                adjusted = true;
            }
        }
        if !adjusted {
            break;
        }
    }
    Point::new(c.p1.x - base_curve.p1.x, c.p1.y - base_curve.p1.y)
}

fn deflect_around_obstacles(
    curve: &mut CubicBezierCurve,
    from: &EntityPath,
    to: &EntityPath,
    nodes: &BTreeMap<EntityPath, NodeCardLayout>,
) {
    let delta = compute_obstacle_deflection(curve, from, to, nodes, 30.0);
    curve.p1.x += delta.x;
    curve.p1.y += delta.y;
    curve.p2.x += delta.x;
    curve.p2.y += delta.y;
}

fn estimate_label_rect(anchor: Point, edge: &RoutedEdgeLayout) -> Rect {
    let proto_chars = edge
        .protocol
        .as_deref()
        .map(|p| p.chars().count() + 3)
        .unwrap_or(0);
    let agg_chars = if edge.aggregated_call_count > 1 { 4 } else { 0 };
    let chars = edge.label.chars().count().min(24) + proto_chars + agg_chars;
    let w = (chars as f32 * 6.3 + 22.0).clamp(74.0, 204.0);
    let h = 30.0;
    Rect::new(anchor.x - w * 0.5, anchor.y - h * 0.5, w, h)
}

fn rect_overlap_area(a: &Rect, b: &Rect) -> f32 {
    let ox = (a.right().min(b.right()) - a.x.max(b.x)).max(0.0);
    let oy = (a.bottom().min(b.bottom()) - a.y.max(b.y)).max(0.0);
    ox * oy
}

fn deoverlap_edge_labels(
    routed: &mut [RoutedEdgeLayout],
    base_anchors: &[f32],
    nodes: &BTreeMap<EntityPath, NodeCardLayout>,
) {
    let node_obstacles: Vec<Rect> = nodes.values().map(|n| n.rect.expand(6.0)).collect();
    let mut placed_rects: Vec<Rect> = Vec::with_capacity(routed.len());

    for (idx, edge) in routed.iter_mut().enumerate() {
        let base_t = base_anchors.get(idx).copied().unwrap_or(0.5);
        let t_candidates = [base_t, 0.50, 0.38, 0.62, 0.30, 0.70, 0.24, 0.76, 0.44];
        let n_candidates = [0.0f32, -14.0, 14.0];
        let mut best_anchor = edge.label_anchor;
        let mut best_score = f32::MAX;

        for &t in &t_candidates {
            let pt = edge.curve.eval_point(t);
            let tan = edge.curve.eval_tangent(t);
            for &n in &n_candidates {
                let anchor = Point::new(pt.x - tan.y * n, pt.y + tan.x * n);
                let cand_rect = estimate_label_rect(anchor, edge);
                let mut score = (t - base_t).abs() * 26.0 + n.abs() * 0.55;
                for obs in &node_obstacles {
                    score += rect_overlap_area(&cand_rect, obs) * 40.0;
                }
                for prev in &placed_rects {
                    score += rect_overlap_area(&cand_rect, &prev.expand(3.0)) * 32.0;
                }
                if score < best_score {
                    best_score = score;
                    best_anchor = anchor;
                }
            }
        }
        edge.label_anchor = best_anchor;
        placed_rects.push(estimate_label_rect(best_anchor, edge));
    }

    let curve_midpoints: Vec<Point> = routed
        .iter()
        .enumerate()
        .map(|(i, e)| e.curve.eval_point(base_anchors.get(i).copied().unwrap_or(0.5)))
        .collect();

    for _ in 0..28 {
        let mut moved = false;
        let len = routed.len();
        for i in 0..len {
            let mut rect_i = estimate_label_rect(routed[i].label_anchor, &routed[i]);
            for j in (i + 1)..len {
                let rect_j = estimate_label_rect(routed[j].label_anchor, &routed[j]);
                if rect_i.intersects(&rect_j) {
                    let overlap_x =
                        (rect_i.right().min(rect_j.right()) - rect_i.x.max(rect_j.x)).max(0.0);
                    let overlap_y =
                        (rect_i.bottom().min(rect_j.bottom()) - rect_i.y.max(rect_j.y)).max(0.0);
                    if overlap_x < overlap_y * 0.7 {
                        let push = overlap_x * 0.5 + 4.0;
                        if routed[i].label_anchor.x <= routed[j].label_anchor.x {
                            routed[i].label_anchor.x -= push;
                            routed[j].label_anchor.x += push;
                        } else {
                            routed[i].label_anchor.x += push;
                            routed[j].label_anchor.x -= push;
                        }
                    } else {
                        let push = overlap_y * 0.5 + 4.0;
                        if routed[i].label_anchor.y <= routed[j].label_anchor.y {
                            routed[i].label_anchor.y -= push;
                            routed[j].label_anchor.y += push;
                        } else {
                            routed[i].label_anchor.y += push;
                            routed[j].label_anchor.y -= push;
                        }
                    }
                    rect_i = estimate_label_rect(routed[i].label_anchor, &routed[i]);
                    moved = true;
                }
            }
            for obs in &node_obstacles {
                if rect_i.intersects(obs) {
                    let dy_up = (rect_i.bottom() - obs.y) + 4.0;
                    let dy_down = (obs.bottom() - rect_i.y) + 4.0;
                    let dx_left = (rect_i.right() - obs.x) + 4.0;
                    let dx_right = (obs.right() - rect_i.x) + 4.0;
                    let shifts = [
                        (0.0, -dy_up),
                        (0.0, dy_down),
                        (-dx_left, 0.0),
                        (dx_right, 0.0),
                    ];
                    let orig = routed[i].label_anchor;
                    let home = curve_midpoints[i];
                    let mut best_anchor = orig;
                    let mut best_cost = f32::MAX;
                    for (sx, sy) in shifts {
                        let cand = Point::new(orig.x + sx, orig.y + sy);
                        let drift = ((cand.x - home.x).powi(2) + (cand.y - home.y).powi(2)).sqrt();
                        if drift > 110.0 {
                            continue;
                        }
                        let cand_rect = estimate_label_rect(cand, &routed[i]);
                        let mut cost = sx.abs() + sy.abs() + drift * 0.85;
                        for o in &node_obstacles {
                            cost += rect_overlap_area(&cand_rect, o) * 40.0;
                        }
                        for (k, other) in routed.iter().enumerate() {
                            if k != i {
                                let other_rect = estimate_label_rect(other.label_anchor, other);
                                cost += rect_overlap_area(&cand_rect, &other_rect) * 36.0;
                            }
                        }
                        if cost < best_cost {
                            best_cost = cost;
                            best_anchor = cand;
                        }
                    }
                    routed[i].label_anchor = best_anchor;
                    rect_i = estimate_label_rect(routed[i].label_anchor, &routed[i]);
                    moved = true;
                }
            }
        }
        if !moved {
            break;
        }
    }
}

fn choose_port_sides(src: &Rect, dst: &Rect) -> (PortSide, PortSide) {
    let sc = src.center();
    let dc = dst.center();
    let dx = dc.x - sc.x;
    let dy = dc.y - sc.y;
    if dx.abs() >= dy.abs() * 0.75 {
        if dx >= 0.0 {
            (PortSide::Right, PortSide::Left)
        } else {
            (PortSide::Left, PortSide::Right)
        }
    } else if dy >= 0.0 {
        (PortSide::Bottom, PortSide::Top)
    } else {
        (PortSide::Top, PortSide::Bottom)
    }
}

fn port_point(rect: &Rect, side: PortSide, idx: usize, total: usize) -> Point {
    let frac = match total {
        0 | 1 => 0.5,
        2 => 0.26 + 0.48 * idx as f32,
        _ => 0.16 + 0.68 * (idx as f32 / (total - 1) as f32),
    };
    match side {
        PortSide::Left => Point::new(rect.x, rect.y + rect.height * frac),
        PortSide::Right => Point::new(rect.right(), rect.y + rect.height * frac),
        PortSide::Top => Point::new(rect.x + rect.width * frac, rect.y),
        PortSide::Bottom => Point::new(rect.x + rect.width * frac, rect.bottom()),
    }
}

fn build_smooth_curve(p0: Point, src_side: PortSide, p3: Point, dst_side: PortSide) -> CubicBezierCurve {
    let dist = ((p3.x - p0.x).powi(2) + (p3.y - p0.y).powi(2)).sqrt();
    let handle = (dist * 0.36).clamp(36.0, 150.0);
    let offset = |pt: Point, side: PortSide| match side {
        PortSide::Left => Point::new(pt.x - handle, pt.y),
        PortSide::Right => Point::new(pt.x + handle, pt.y),
        PortSide::Top => Point::new(pt.x, pt.y - handle),
        PortSide::Bottom => Point::new(pt.x, pt.y + handle),
    };
    CubicBezierCurve {
        p0,
        p1: offset(p0, src_side),
        p2: offset(p3, dst_side),
        p3,
    }
}
