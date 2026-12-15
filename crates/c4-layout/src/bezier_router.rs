use std::collections::BTreeMap;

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

pub fn route_edges(
    graph: &ProjectedScopeGraph,
    nodes: &BTreeMap<EntityPath, NodeCardLayout>,
) -> Vec<RoutedEdgeLayout> {
    let mut port_counts: BTreeMap<(EntityPath, PortSide), usize> = BTreeMap::new();
    let mut edge_sides: Vec<(PortSide, PortSide)> = Vec::with_capacity(graph.relationships.len());

    for rel in &graph.relationships {
        let (src_side, dst_side) = match (nodes.get(&rel.from), nodes.get(&rel.to)) {
            (Some(src), Some(dst)) => choose_port_sides(&src.rect, &dst.rect),
            _ => (PortSide::Right, PortSide::Left),
        };
        *port_counts.entry((rel.from.clone(), src_side)).or_insert(0) += 1;
        *port_counts.entry((rel.to.clone(), dst_side)).or_insert(0) += 1;
        edge_sides.push((src_side, dst_side));
    }

    let mut port_cursors: BTreeMap<(EntityPath, PortSide), usize> = BTreeMap::new();
    let mut routed = Vec::with_capacity(graph.relationships.len());

    for (rel, (src_side, dst_side)) in graph.relationships.iter().zip(edge_sides.into_iter()) {
        let (Some(src), Some(dst)) = (nodes.get(&rel.from), nodes.get(&rel.to)) else {
            continue;
        };
        let src_total = *port_counts.get(&(rel.from.clone(), src_side)).unwrap_or(&1);
        let src_idx = *port_cursors.entry((rel.from.clone(), src_side)).or_insert(0);
        *port_cursors.get_mut(&(rel.from.clone(), src_side)).unwrap() += 1;

        let dst_total = *port_counts.get(&(rel.to.clone(), dst_side)).unwrap_or(&1);
        let dst_idx = *port_cursors.entry((rel.to.clone(), dst_side)).or_insert(0);
        *port_cursors.get_mut(&(rel.to.clone(), dst_side)).unwrap() += 1;

        let p0 = port_point(&src.rect, src_side, src_idx, src_total);
        let p3 = port_point(&dst.rect, dst_side, dst_idx, dst_total);
        let mut curve = build_smooth_curve(p0, src_side, p3, dst_side);

        for (other_id, other_layout) in nodes {
            if other_id == &rel.from || other_id == &rel.to {
                continue;
            }
            let mid = curve.eval_point(0.5);
            let padded = other_layout.rect.expand(14.0);
            if padded.contains(mid) {
                let deflect = if mid.y <= padded.center().y {
                    -(padded.height * 0.65)
                } else {
                    padded.height * 0.65
                };
                curve.p1.y += deflect;
                curve.p2.y += deflect;
            }
        }

        let label_anchor = curve.eval_point(0.5);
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

    routed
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
    let frac = (idx as f32 + 1.0) / (total as f32 + 1.0);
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
