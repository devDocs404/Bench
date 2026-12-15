//! Wall thickness: how thick the solid is behind each part of the surface.
//!
//! For every triangle a ray is cast from its centre straight into the part (against its
//! outward normal). The distance to where the ray leaves the solid again is the local wall
//! thickness. Results are kept as an area-weighted histogram, so the UI can ask
//! "how much of the surface is thinner than X mm" for any X without re-reading the mesh.
//! Triangles are found through a bounding-volume hierarchy, so large meshes stay fast.

use serde::{Deserialize, Serialize};

/// Histogram bin width, mm.
pub const BIN_MM: f64 = 0.1;
/// Number of bins: thicknesses from 0 to 3 mm. Anything thicker is not stored.
pub const BINS: usize = 30;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Thickness {
    /// Surface area, mm², whose wall thickness falls in [i·0.1, (i+1)·0.1) mm.
    pub hist: Vec<f64>,
    /// Surface area that was measured (rays that found the far side), mm².
    pub measured_area: f64,
    /// Thinnest wall found, mm. Ignores slivers under 1 % of a bin of area (stray triangles).
    pub min_mm: Option<f64>,
}

type V = [f64; 3];

#[inline]
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
#[inline]
fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
#[inline]
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

struct Tri {
    a: V,
    e1: V,
    e2: V,
    /// Unit outward normal (zero for degenerate triangles).
    n: V,
    area: f64,
    centre: V,
}

#[derive(Clone, Copy)]
struct Aabb {
    min: V,
    max: V,
}

impl Aabb {
    fn empty() -> Self {
        Self { min: [f64::MAX; 3], max: [f64::MIN; 3] }
    }
    fn grow(&mut self, p: V) {
        for i in 0..3 {
            self.min[i] = self.min[i].min(p[i]);
            self.max[i] = self.max[i].max(p[i]);
        }
    }
    fn merge(&mut self, o: &Aabb) {
        self.grow(o.min);
        self.grow(o.max);
    }
    /// Slab test; returns the entry distance if the ray hits within `t_max`.
    fn hit(&self, o: V, inv: V, t_max: f64) -> Option<f64> {
        let (mut t0, mut t1) = (0.0f64, t_max);
        for i in 0..3 {
            let mut a = (self.min[i] - o[i]) * inv[i];
            let mut b = (self.max[i] - o[i]) * inv[i];
            if a > b {
                std::mem::swap(&mut a, &mut b);
            }
            // NaN (0 × ∞) means the ray lies in the slab plane: no constraint.
            if !a.is_nan() {
                t0 = t0.max(a);
            }
            if !b.is_nan() {
                t1 = t1.min(b);
            }
            if t0 > t1 {
                return None;
            }
        }
        Some(t0)
    }
}

enum Node {
    Leaf { bb: Aabb, start: usize, end: usize },
    Inner { bb: Aabb, left: usize, right: usize },
}

struct Bvh {
    nodes: Vec<Node>,
    order: Vec<usize>,
}

const LEAF_SIZE: usize = 4;

impl Bvh {
    fn build(tris: &[Tri], boxes: &[Aabb]) -> Self {
        let mut bvh = Bvh { nodes: Vec::with_capacity(tris.len() * 2 / LEAF_SIZE + 1), order: (0..tris.len()).collect() };
        if !tris.is_empty() {
            bvh.split(tris, boxes, 0, tris.len());
        }
        bvh
    }

    fn split(&mut self, tris: &[Tri], boxes: &[Aabb], start: usize, end: usize) -> usize {
        let mut bb = Aabb::empty();
        let mut cb = Aabb::empty();
        for &i in &self.order[start..end] {
            bb.merge(&boxes[i]);
            cb.grow(tris[i].centre);
        }
        let id = self.nodes.len();
        if end - start <= LEAF_SIZE {
            self.nodes.push(Node::Leaf { bb, start, end });
            return id;
        }
        let ext = sub(cb.max, cb.min);
        let axis = if ext[0] >= ext[1] && ext[0] >= ext[2] { 0 } else if ext[1] >= ext[2] { 1 } else { 2 };
        let mid = (start + end) / 2;
        self.order[start..end].select_nth_unstable_by(mid - start, |&a, &b| {
            tris[a].centre[axis].partial_cmp(&tris[b].centre[axis]).unwrap_or(std::cmp::Ordering::Equal)
        });
        self.nodes.push(Node::Leaf { bb, start: 0, end: 0 }); // placeholder
        let left = self.split(tris, boxes, start, mid);
        let right = self.split(tris, boxes, mid, end);
        self.nodes[id] = Node::Inner { bb, left, right };
        id
    }

    /// Nearest triangle hit by the ray (origin `o`, unit direction `d`), skipping `skip`.
    fn nearest(&self, tris: &[Tri], o: V, d: V, skip: usize) -> Option<(f64, usize)> {
        let inv = [1.0 / d[0], 1.0 / d[1], 1.0 / d[2]];
        let mut best: Option<(f64, usize)> = None;
        let mut stack = vec![0usize];
        while let Some(n) = stack.pop() {
            let t_max = best.map_or(f64::MAX, |b| b.0);
            match &self.nodes[n] {
                Node::Leaf { bb, start, end } => {
                    if bb.hit(o, inv, t_max).is_none() {
                        continue;
                    }
                    for &i in &self.order[*start..*end] {
                        if i == skip {
                            continue;
                        }
                        if let Some(t) = ray_tri(&tris[i], o, d) {
                            if t < best.map_or(f64::MAX, |b| b.0) {
                                best = Some((t, i));
                            }
                        }
                    }
                }
                Node::Inner { bb, left, right } => {
                    if bb.hit(o, inv, t_max).is_some() {
                        stack.push(*left);
                        stack.push(*right);
                    }
                }
            }
        }
        best
    }
}

/// Möller–Trumbore; distance along the ray, if it hits in front of the origin.
fn ray_tri(t: &Tri, o: V, d: V) -> Option<f64> {
    let p = cross(d, t.e2);
    let det = dot(t.e1, p);
    if det.abs() < 1e-12 {
        return None;
    }
    let inv = 1.0 / det;
    let s = sub(o, t.a);
    let u = dot(s, p) * inv;
    if !(-1e-9..=1.0 + 1e-9).contains(&u) {
        return None;
    }
    let q = cross(s, t.e1);
    let v = dot(d, q) * inv;
    if v < -1e-9 || u + v > 1.0 + 1e-9 {
        return None;
    }
    let dist = dot(t.e2, q) * inv;
    (dist > 1e-6).then_some(dist)
}

/// Wall thickness behind each triangle, mm, in mesh order; `-1` where nothing was
/// measured (degenerate triangle, or the ray never found the far side).
pub fn per_triangle(positions: &[f32], inverted: bool) -> Vec<f32> {
    let (_, dist) = cast(positions, inverted);
    dist.into_iter().map(|d| d.map_or(-1.0, |d| d as f32)).collect()
}

/// Casts one ray per triangle. Returns each triangle's area and measured thickness.
fn cast(positions: &[f32], inverted: bool) -> (Vec<f64>, Vec<Option<f64>>) {
    let flip = if inverted { -1.0 } else { 1.0 };
    let mut tris = Vec::with_capacity(positions.len() / 9);
    let mut boxes = Vec::with_capacity(positions.len() / 9);
    for t in positions.chunks_exact(9) {
        let v = |k: usize| [t[3 * k] as f64, t[3 * k + 1] as f64, t[3 * k + 2] as f64];
        let (a, b, c) = (v(0), v(1), v(2));
        let (e1, e2) = (sub(b, a), sub(c, a));
        let nn = cross(e1, e2);
        let len = dot(nn, nn).sqrt();
        let n = if len > 0.0 { [flip * nn[0] / len, flip * nn[1] / len, flip * nn[2] / len] } else { [0.0; 3] };
        let centre = [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0, (a[2] + b[2] + c[2]) / 3.0];
        let mut bb = Aabb::empty();
        bb.grow(a);
        bb.grow(b);
        bb.grow(c);
        tris.push(Tri { a, e1, e2, n, area: 0.5 * len, centre });
        boxes.push(bb);
    }

    let bvh = Bvh::build(&tris, &boxes);
    let dist = tris
        .iter()
        .enumerate()
        .map(|(i, t)| {
            if t.area <= 0.0 {
                return None;
            }
            let d = [-t.n[0], -t.n[1], -t.n[2]];
            let o = [t.centre[0] + d[0] * 1e-5, t.centre[1] + d[1] * 1e-5, t.centre[2] + d[2] * 1e-5];
            let (dist, j) = bvh.nearest(&tris, o, d, i)?;
            // The far side must face away from us (the ray is leaving the solid there).
            (dot(tris[j].n, d) > 0.0).then_some(dist)
        })
        .collect();
    (tris.iter().map(|t| t.area).collect(), dist)
}

/// Measure wall thickness. `positions` is the triangle soup (9 f32 per triangle);
/// `inverted` flips the normals of meshes wound inside-out.
pub fn measure(positions: &[f32], inverted: bool) -> Thickness {
    let (areas, dists) = cast(positions, inverted);
    let mut hist = vec![0.0; BINS];
    let mut measured = 0.0;
    let mut samples: Vec<(f64, f64)> = Vec::new(); // (thickness, area) under 3 mm

    for (area, dist) in areas.into_iter().zip(dists) {
        let Some(dist) = dist else { continue };
        measured += area;
        let bin = (dist / BIN_MM) as usize;
        if bin < BINS {
            hist[bin] += area;
            samples.push((dist, area));
        }
    }

    // Thinnest wall that covers a meaningful area, so one stray sliver doesn't decide it.
    samples.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let floor = (measured * 1e-4).max(0.01);
    let mut acc = 0.0;
    let mut min_mm = None;
    for (d, a) in &samples {
        acc += a;
        if acc >= floor {
            min_mm = Some(*d);
            break;
        }
    }
    Thickness { hist, measured_area: measured, min_mm }
}

impl Thickness {
    /// Share (0–1) of the measured surface thinner than `mm`.
    pub fn share_below(&self, mm: f64) -> f64 {
        if self.measured_area <= 0.0 {
            return 0.0;
        }
        let bins = ((mm / BIN_MM).round() as usize).min(self.hist.len());
        self.hist[..bins].iter().sum::<f64>() / self.measured_area
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::tests::cube;
    use crate::mesh::Mesh;

    #[test]
    fn solid_cube_is_thick() {
        let t = measure(&cube(10.0, 10.0, 10.0).positions, false);
        assert!((t.measured_area - 600.0).abs() < 1e-6);
        assert_eq!(t.share_below(3.0), 0.0);
        assert_eq!(t.min_mm, None);
    }

    #[test]
    fn thin_plate_is_flagged() {
        // 40 × 40 plate, 1.0 mm thick: the big faces are 1.0 mm walls.
        let t = measure(&cube(40.0, 40.0, 1.0).positions, false);
        let big = 2.0 * 1600.0;
        assert!((t.share_below(1.2) - big / t.measured_area).abs() < 1e-9);
        assert!((t.min_mm.unwrap() - 1.0).abs() < 1e-4);
    }

    #[test]
    fn per_triangle_matches_the_plate() {
        let m = cube(40.0, 40.0, 1.0);
        let t = per_triangle(&m.positions, false);
        assert_eq!(t.len(), 12);
        // Top and bottom faces (4 triangles) see the 1 mm wall; sides see 40 mm.
        assert_eq!(t.iter().filter(|d| (**d - 1.0).abs() < 1e-4).count(), 4);
        assert_eq!(t.iter().filter(|d| (**d - 40.0).abs() < 1e-3).count(), 8);
    }

    #[test]
    fn inverted_winding_still_measures() {
        let mut m = cube(40.0, 40.0, 1.5);
        for t in m.positions.chunks_exact_mut(9) {
            for k in 0..3 {
                t.swap(3 + k, 6 + k);
            }
        }
        let t = measure(&Mesh { positions: m.positions }.positions, true);
        assert!((t.min_mm.unwrap() - 1.5).abs() < 1e-4);
        assert!(t.share_below(1.6) > 0.9);
        assert!(t.share_below(1.2) == 0.0);
    }
}

/// `BENCH_THICKNESS_FILES="a.stl;b.stl" cargo test -p bench-core --release thickness_report -- --ignored --nocapture`
#[cfg(test)]
#[test]
#[ignore]
fn thickness_report() {
    let files = std::env::var("BENCH_THICKNESS_FILES").unwrap_or_default();
    for f in files.split(';').filter(|f| !f.is_empty()) {
        let mesh = crate::stl::parse(&std::fs::read(f).unwrap()).unwrap();
        let start = std::time::Instant::now();
        let s = mesh.stats();
        let t = &s.thickness;
        println!(
            "{f}: {} tris, {:?} | min {:?} mm | <1.2: {:.1}% | <1.6: {:.1}%",
            s.triangles,
            start.elapsed(),
            t.min_mm.map(|m| (m * 100.0).round() / 100.0),
            t.share_below(1.2) * 100.0,
            t.share_below(1.6) * 100.0
        );
    }
}
