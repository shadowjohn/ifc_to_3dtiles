use std::collections::{HashMap, HashSet};

use anyhow::{Result, anyhow, bail};

use crate::step::{StepIndex, extract_first_ref, extract_refs, numbers_in, split_arguments};

const CIRCLE_EXTRUSION_SEGMENT_CHOICES: [usize; 3] = [24, 48, 64];
const DEFAULT_CIRCLE_EXTRUSION_MAX_SAGITTA: f64 = 0.025;
const POLYGON_TRIANGULATION_EPSILON: f64 = 1e-9;
const SURFACE_AWARE_MAX_SMOOTH_ANGLE_DEG: f64 = 60.0;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    pub fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    pub fn cross(self, other: Self) -> Self {
        Self {
            x: self.y * other.z - self.z * other.y,
            y: self.z * other.x - self.x * other.z,
            z: self.x * other.y - self.y * other.x,
        }
    }

    pub fn length(self) -> f64 {
        self.dot(self).sqrt()
    }

    pub fn normalized(self) -> Self {
        let len = self.length();
        if len <= f64::EPSILON {
            self
        } else {
            self / len
        }
    }

    pub fn to_array(self) -> [f64; 3] {
        [self.x, self.y, self.z]
    }
}

impl std::ops::Add for Vec3 {
    type Output = Self;
    fn add(self, rhs: Self) -> Self::Output {
        Self::new(self.x + rhs.x, self.y + rhs.y, self.z + rhs.z)
    }
}

impl std::ops::Sub for Vec3 {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self::Output {
        Self::new(self.x - rhs.x, self.y - rhs.y, self.z - rhs.z)
    }
}

impl std::ops::Mul<f64> for Vec3 {
    type Output = Self;
    fn mul(self, rhs: f64) -> Self::Output {
        Self::new(self.x * rhs, self.y * rhs, self.z * rhs)
    }
}

impl std::ops::Div<f64> for Vec3 {
    type Output = Self;
    fn div(self, rhs: f64) -> Self::Output {
        Self::new(self.x / rhs, self.y / rhs, self.z / rhs)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mat4 {
    pub m: [[f64; 4]; 4],
}

#[derive(Debug, Clone, Copy)]
struct Vec2 {
    x: f64,
    y: f64,
}

impl Mat4 {
    pub fn identity() -> Self {
        Self {
            m: [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        }
    }

    pub fn from_basis(origin: Vec3, x: Vec3, y: Vec3, z: Vec3) -> Self {
        Self {
            m: [
                [x.x, y.x, z.x, origin.x],
                [x.y, y.y, z.y, origin.y],
                [x.z, y.z, z.z, origin.z],
                [0.0, 0.0, 0.0, 1.0],
            ],
        }
    }

    pub fn transform_point(self, p: Vec3) -> Vec3 {
        Vec3 {
            x: self.m[0][0] * p.x + self.m[0][1] * p.y + self.m[0][2] * p.z + self.m[0][3],
            y: self.m[1][0] * p.x + self.m[1][1] * p.y + self.m[1][2] * p.z + self.m[1][3],
            z: self.m[2][0] * p.x + self.m[2][1] * p.y + self.m[2][2] * p.z + self.m[2][3],
        }
    }
}

impl std::ops::Mul for Mat4 {
    type Output = Self;

    fn mul(self, rhs: Self) -> Self::Output {
        let mut out = [[0.0; 4]; 4];
        for (r, row) in out.iter_mut().enumerate() {
            for (c, value) in row.iter_mut().enumerate() {
                *value = self.m[r][0] * rhs.m[0][c]
                    + self.m[r][1] * rhs.m[1][c]
                    + self.m[r][2] * rhs.m[2][c]
                    + self.m[r][3] * rhs.m[3][c];
            }
        }
        Self { m: out }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Bounds {
    pub min: Vec3,
    pub max: Vec3,
}

impl Bounds {
    pub fn empty() -> Self {
        Self {
            min: Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY),
            max: Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY),
        }
    }

    pub fn include(&mut self, p: Vec3) {
        self.min.x = self.min.x.min(p.x);
        self.min.y = self.min.y.min(p.y);
        self.min.z = self.min.z.min(p.z);
        self.max.x = self.max.x.max(p.x);
        self.max.y = self.max.y.max(p.y);
        self.max.z = self.max.z.max(p.z);
    }

    pub fn include_bounds(&mut self, other: &Bounds) {
        if other.is_valid() {
            self.include(other.min);
            self.include(other.max);
        }
    }

    pub fn is_valid(&self) -> bool {
        self.min.x.is_finite() && self.max.x.is_finite()
    }

    pub fn center(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }

    pub fn size(&self) -> Vec3 {
        self.max - self.min
    }
}

#[derive(Debug, Clone)]
pub struct Mesh {
    pub positions: Vec<[f64; 3]>,
    pub normals: Vec<[f64; 3]>,
    pub colors: Vec<[f32; 4]>,
    pub batch_ids: Vec<u16>,
    pub item_ids: Vec<u32>,
    pub bounds: Bounds,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CleanEdgeKind {
    Boundary,
    Crease,
    ItemBoundary,
    ProductBoundary,
    MaterialBoundary,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct CleanEdgeSegment {
    pub start: [f64; 3],
    pub end: [f64; 3],
    pub kind: CleanEdgeKind,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct MeshEdgeDiagnostics {
    pub triangle_count: usize,
    pub all_triangle_edge_count: usize,
    pub candidate_edge_count: usize,
    pub unique_edge_count: usize,
    pub boundary_edge_count: usize,
    pub crease_edge_count: usize,
    pub coplanar_shared_edge_count: usize,
    pub item_boundary_edge_count: usize,
    pub product_boundary_edge_count: usize,
    pub material_boundary_edge_count: usize,
    pub removed_short_edge_count: usize,
    pub clean_edge_count: usize,
    pub clean_edges: Vec<CleanEdgeSegment>,
}

#[derive(Debug, Clone, Copy)]
pub struct EdgeDiagnosticOptions {
    pub crease_angle_deg: f64,
    pub tolerance: f64,
    pub min_edge_length: f64,
}

impl Mesh {
    pub fn new() -> Self {
        Self {
            positions: Vec::new(),
            normals: Vec::new(),
            colors: Vec::new(),
            batch_ids: Vec::new(),
            item_ids: Vec::new(),
            bounds: Bounds::empty(),
        }
    }

    pub fn triangle_count(&self) -> usize {
        self.positions.len() / 3
    }

    pub fn is_empty(&self) -> bool {
        self.positions.is_empty()
    }

    pub fn append_with_batch(&mut self, other: &Mesh, batch_id: u16) {
        self.positions.extend_from_slice(&other.positions);
        self.normals.extend_from_slice(&other.normals);
        self.colors.extend_from_slice(&other.colors);
        self.batch_ids
            .extend(std::iter::repeat_n(batch_id, other.positions.len()));
        if other.item_ids.len() == other.positions.len() {
            self.item_ids.extend_from_slice(&other.item_ids);
        } else {
            self.item_ids
                .extend(std::iter::repeat_n(0, other.positions.len()));
        }
        self.bounds.include_bounds(&other.bounds);
    }

    pub fn set_item_id(&mut self, item_id: u32) {
        self.item_ids.clear();
        self.item_ids
            .extend(std::iter::repeat_n(item_id, self.positions.len()));
    }

    pub fn translate(&mut self, delta: Vec3) {
        self.bounds = Bounds::empty();
        for p in &mut self.positions {
            p[0] += delta.x;
            p[1] += delta.y;
            p[2] += delta.z;
            self.bounds.include(Vec3::new(p[0], p[1], p[2]));
        }
    }

    pub fn edge_diagnostics(&self, crease_angle_deg: f64, tolerance: f64) -> MeshEdgeDiagnostics {
        self.edge_diagnostics_with_options(EdgeDiagnosticOptions {
            crease_angle_deg,
            tolerance,
            min_edge_length: 0.0,
        })
    }

    pub fn edge_diagnostics_with_options(
        &self,
        options: EdgeDiagnosticOptions,
    ) -> MeshEdgeDiagnostics {
        let crease_angle_deg = options.crease_angle_deg;
        let tolerance = if options.tolerance.is_finite() && options.tolerance > 0.0 {
            options.tolerance
        } else {
            1e-6
        };
        let min_edge_length =
            if options.min_edge_length.is_finite() && options.min_edge_length > 0.0 {
                options.min_edge_length
            } else {
                0.0
            };
        let crease_angle_deg = crease_angle_deg.clamp(0.0, 180.0);
        let cos_limit = crease_angle_deg.to_radians().cos();
        let mut edges = HashMap::<EdgeKey, EdgeAccumulator>::new();
        let mut triangle_count = 0usize;

        for triangle_start in (0..self.positions.len()).step_by(3) {
            if triangle_start + 2 >= self.positions.len() {
                break;
            }
            let a = point_at(&self.positions, triangle_start);
            let b = point_at(&self.positions, triangle_start + 1);
            let c = point_at(&self.positions, triangle_start + 2);
            let normal = (b - a).cross(c - a).normalized();
            if normal.length() <= f64::EPSILON {
                continue;
            }
            triangle_count += 1;
            let batch_id = self
                .batch_ids
                .get(triangle_start)
                .copied()
                .unwrap_or_default();
            let item_id = self
                .item_ids
                .get(triangle_start)
                .copied()
                .unwrap_or_default();
            let color = triangle_color_key(&self.colors, triangle_start);
            add_edge(
                &mut edges, a, b, normal, batch_id, item_id, color, tolerance,
            );
            add_edge(
                &mut edges, b, c, normal, batch_id, item_id, color, tolerance,
            );
            add_edge(
                &mut edges, c, a, normal, batch_id, item_id, color, tolerance,
            );
        }

        let mut boundary_edge_count = 0usize;
        let mut crease_edge_count = 0usize;
        let mut coplanar_shared_edge_count = 0usize;
        let mut item_boundary_edge_count = 0usize;
        let mut product_boundary_edge_count = 0usize;
        let mut material_boundary_edge_count = 0usize;
        let mut removed_short_edge_count = 0usize;
        let mut clean_edges = Vec::new();

        for edge in edges.values() {
            if edge.length() < min_edge_length {
                removed_short_edge_count += 1;
                continue;
            }

            let kind = if edge.face_count == 1 {
                boundary_edge_count += 1;
                Some(CleanEdgeKind::Boundary)
            } else if edge.unique_batch_count() > 1 {
                product_boundary_edge_count += 1;
                Some(CleanEdgeKind::ProductBoundary)
            } else if edge.unique_item_count() > 1 {
                item_boundary_edge_count += 1;
                Some(CleanEdgeKind::ItemBoundary)
            } else if edge.unique_color_count() > 1 {
                material_boundary_edge_count += 1;
                Some(CleanEdgeKind::MaterialBoundary)
            } else if edge.max_normal_delta_cos() < cos_limit {
                crease_edge_count += 1;
                Some(CleanEdgeKind::Crease)
            } else {
                coplanar_shared_edge_count += 1;
                None
            };

            if let Some(kind) = kind {
                clean_edges.push(CleanEdgeSegment {
                    start: edge.start.to_array(),
                    end: edge.end.to_array(),
                    kind,
                });
            }
        }

        MeshEdgeDiagnostics {
            triangle_count,
            all_triangle_edge_count: triangle_count * 3,
            candidate_edge_count: edges.len(),
            unique_edge_count: edges.len(),
            boundary_edge_count,
            crease_edge_count,
            coplanar_shared_edge_count,
            item_boundary_edge_count,
            product_boundary_edge_count,
            material_boundary_edge_count,
            removed_short_edge_count,
            clean_edge_count: clean_edges.len(),
            clean_edges,
        }
    }

    pub fn with_smoothed_normals_by_position(&self, tolerance: f64) -> Self {
        self.with_smoothed_normals_by_position_angle(tolerance, 180.0)
    }

    pub fn with_smoothed_normals_by_position_angle(&self, tolerance: f64, angle_deg: f64) -> Self {
        let tolerance = if tolerance.is_finite() && tolerance > 0.0 {
            tolerance
        } else {
            1e-6
        };
        let cos_limit = angle_deg.clamp(0.0, 180.0).to_radians().cos();
        let mut groups = HashMap::<(u16, i64, i64, i64), Vec<(usize, Vec3)>>::new();

        for (index, position) in self.positions.iter().enumerate() {
            let normal = self
                .normals
                .get(index)
                .map(|normal| Vec3::new(normal[0], normal[1], normal[2]).normalized())
                .unwrap_or_else(|| Vec3::new(0.0, 0.0, 1.0));
            let batch_id = self.batch_ids.get(index).copied().unwrap_or_default();
            groups
                .entry(normal_key(batch_id, position, tolerance))
                .or_default()
                .push((index, normal));
        }

        let mut smoothed = self.clone();
        for values in groups.values() {
            for (index, source_normal) in values {
                let mut sum = Vec3::default();
                for (_, candidate) in values {
                    if source_normal.dot(*candidate) >= cos_limit {
                        sum = sum + *candidate;
                    }
                }
                let normal = if sum.length() > f64::EPSILON {
                    sum.normalized()
                } else {
                    *source_normal
                };
                if let Some(target) = smoothed.normals.get_mut(*index) {
                    *target = normal.to_array();
                }
            }
        }

        smoothed
    }

    pub fn with_smoothed_normals_for_batches(
        &self,
        tolerance: f64,
        angle_deg: f64,
        selected_batches: &HashSet<u16>,
    ) -> Self {
        if selected_batches.is_empty() {
            return self.clone();
        }

        let tolerance = if tolerance.is_finite() && tolerance > 0.0 {
            tolerance
        } else {
            1e-6
        };
        let cos_limit = angle_deg.clamp(0.0, 180.0).to_radians().cos();
        let mut groups = HashMap::<(u16, i64, i64, i64), Vec<(usize, Vec3)>>::new();

        for (index, position) in self.positions.iter().enumerate() {
            let normal = self
                .normals
                .get(index)
                .map(|normal| Vec3::new(normal[0], normal[1], normal[2]).normalized())
                .unwrap_or_else(|| Vec3::new(0.0, 0.0, 1.0));
            let batch_id = self.batch_ids.get(index).copied().unwrap_or_default();
            if selected_batches.contains(&batch_id) {
                groups
                    .entry(normal_key(batch_id, position, tolerance))
                    .or_default()
                    .push((index, normal));
            }
        }

        let mut smoothed = self.clone();
        for values in groups.values() {
            for (index, source_normal) in values {
                let mut sum = Vec3::default();
                for (_, candidate) in values {
                    if source_normal.dot(*candidate) >= cos_limit {
                        sum = sum + *candidate;
                    }
                }
                let normal = if sum.length() > f64::EPSILON {
                    sum.normalized()
                } else {
                    *source_normal
                };
                if let Some(target) = smoothed.normals.get_mut(*index) {
                    *target = normal.to_array();
                }
            }
        }

        smoothed
    }

    pub fn with_surface_aware_smoothed_normals(
        &self,
        tolerance: f64,
        smooth_angle_deg: f64,
    ) -> Self {
        let tolerance = if tolerance.is_finite() && tolerance > 0.0 {
            tolerance
        } else {
            1e-6
        };
        let smooth_angle_deg = smooth_angle_deg
            .clamp(0.0, 180.0)
            .min(SURFACE_AWARE_MAX_SMOOTH_ANGLE_DEG);
        let cos_limit = smooth_angle_deg.to_radians().cos();
        let mut groups = HashMap::<(u16, i64, i64, i64), Vec<NormalSample>>::new();

        for sample in self.weighted_normal_samples() {
            let Some(position) = self.positions.get(sample.index) else {
                continue;
            };
            let batch_id = self
                .batch_ids
                .get(sample.index)
                .copied()
                .unwrap_or_default();
            groups
                .entry(normal_key(batch_id, position, tolerance))
                .or_default()
                .push(sample);
        }

        let mut smoothed = self.clone();
        for values in groups.values() {
            for source in values {
                let mut sum = Vec3::default();
                for candidate in values {
                    let alignment = source.normal.dot(candidate.normal);
                    if alignment >= cos_limit {
                        sum = sum + candidate.normal * candidate.weight;
                    }
                }
                let normal = if sum.length() > f64::EPSILON {
                    sum.normalized()
                } else {
                    source.normal
                };
                if let Some(target) = smoothed.normals.get_mut(source.index) {
                    *target = normal.to_array();
                }
            }
        }

        smoothed
    }

    fn weighted_normal_samples(&self) -> Vec<NormalSample> {
        let mut samples = Vec::with_capacity(self.positions.len());
        for index in 0..self.positions.len() {
            samples.push(NormalSample {
                index,
                normal: self.vertex_normal_or_default(index),
                weight: 1.0,
            });
        }

        for triangle_start in (0..self.positions.len()).step_by(3) {
            if triangle_start + 2 >= self.positions.len() {
                break;
            }
            let a = Vec3::new(
                self.positions[triangle_start][0],
                self.positions[triangle_start][1],
                self.positions[triangle_start][2],
            );
            let b = Vec3::new(
                self.positions[triangle_start + 1][0],
                self.positions[triangle_start + 1][1],
                self.positions[triangle_start + 1][2],
            );
            let c = Vec3::new(
                self.positions[triangle_start + 2][0],
                self.positions[triangle_start + 2][1],
                self.positions[triangle_start + 2][2],
            );
            let area = (b - a).cross(c - a).length() * 0.5;
            if area <= f64::EPSILON {
                continue;
            }

            let angles = [
                corner_angle(a, b, c),
                corner_angle(b, c, a),
                corner_angle(c, a, b),
            ];
            for (offset, angle) in angles.into_iter().enumerate() {
                if let Some(sample) = samples.get_mut(triangle_start + offset) {
                    sample.weight = (area * angle.max(1e-9)).max(1e-9);
                }
            }
        }

        samples
    }

    fn vertex_normal_or_default(&self, index: usize) -> Vec3 {
        self.normals
            .get(index)
            .map(|normal| Vec3::new(normal[0], normal[1], normal[2]).normalized())
            .filter(|normal| normal.length() > f64::EPSILON)
            .unwrap_or_else(|| Vec3::new(0.0, 0.0, 1.0))
    }
}

#[derive(Debug, Clone, Copy)]
struct NormalSample {
    index: usize,
    normal: Vec3,
    weight: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct PointKey(i64, i64, i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct EdgeKey {
    a: PointKey,
    b: PointKey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct ColorKey([u8; 4]);

#[derive(Debug, Clone)]
struct EdgeAccumulator {
    start: Vec3,
    end: Vec3,
    normals: Vec<Vec3>,
    batch_ids: Vec<u16>,
    item_ids: Vec<u32>,
    colors: Vec<ColorKey>,
    face_count: usize,
}

impl EdgeAccumulator {
    fn new(start: Vec3, end: Vec3) -> Self {
        Self {
            start,
            end,
            normals: Vec::new(),
            batch_ids: Vec::new(),
            item_ids: Vec::new(),
            colors: Vec::new(),
            face_count: 0,
        }
    }

    fn add(&mut self, normal: Vec3, batch_id: u16, item_id: u32, color: ColorKey) {
        self.normals.push(normal);
        self.batch_ids.push(batch_id);
        self.item_ids.push(item_id);
        self.colors.push(color);
        self.face_count += 1;
    }

    fn unique_batch_count(&self) -> usize {
        self.batch_ids.iter().copied().collect::<HashSet<_>>().len()
    }

    fn unique_item_count(&self) -> usize {
        self.item_ids.iter().copied().collect::<HashSet<_>>().len()
    }

    fn unique_color_count(&self) -> usize {
        self.colors.iter().copied().collect::<HashSet<_>>().len()
    }

    fn length(&self) -> f64 {
        (self.end - self.start).length()
    }

    fn max_normal_delta_cos(&self) -> f64 {
        let mut min_alignment = 1.0;
        for (left_index, left) in self.normals.iter().enumerate() {
            for right in self.normals.iter().skip(left_index + 1) {
                min_alignment = f64::min(min_alignment, left.dot(*right).abs().clamp(-1.0, 1.0));
            }
        }
        min_alignment
    }
}

fn point_at(positions: &[[f64; 3]], index: usize) -> Vec3 {
    let p = positions[index];
    Vec3::new(p[0], p[1], p[2])
}

fn triangle_color_key(colors: &[[f32; 4]], triangle_start: usize) -> ColorKey {
    if triangle_start + 2 >= colors.len() {
        return ColorKey([255, 255, 255, 255]);
    }
    let mut rgba = [0u8; 4];
    for channel in 0..4 {
        let average = (colors[triangle_start][channel]
            + colors[triangle_start + 1][channel]
            + colors[triangle_start + 2][channel])
            / 3.0;
        rgba[channel] = (average.clamp(0.0, 1.0) * 255.0).round() as u8;
    }
    ColorKey(rgba)
}

fn point_key(point: Vec3, tolerance: f64) -> PointKey {
    PointKey(
        (point.x / tolerance).round() as i64,
        (point.y / tolerance).round() as i64,
        (point.z / tolerance).round() as i64,
    )
}

fn edge_key(a: Vec3, b: Vec3, tolerance: f64) -> EdgeKey {
    let ka = point_key(a, tolerance);
    let kb = point_key(b, tolerance);
    if ka <= kb {
        EdgeKey { a: ka, b: kb }
    } else {
        EdgeKey { a: kb, b: ka }
    }
}

fn add_edge(
    edges: &mut HashMap<EdgeKey, EdgeAccumulator>,
    start: Vec3,
    end: Vec3,
    normal: Vec3,
    batch_id: u16,
    item_id: u32,
    color: ColorKey,
    tolerance: f64,
) {
    edges
        .entry(edge_key(start, end, tolerance))
        .or_insert_with(|| EdgeAccumulator::new(start, end))
        .add(normal, batch_id, item_id, color);
}

fn normal_key(batch_id: u16, position: &[f64; 3], tolerance: f64) -> (u16, i64, i64, i64) {
    (
        batch_id,
        (position[0] / tolerance).round() as i64,
        (position[1] / tolerance).round() as i64,
        (position[2] / tolerance).round() as i64,
    )
}

fn corner_angle(origin: Vec3, a: Vec3, b: Vec3) -> f64 {
    let va = a - origin;
    let vb = b - origin;
    let denom = va.length() * vb.length();
    if denom <= f64::EPSILON {
        return 0.0;
    }
    (va.dot(vb) / denom).clamp(-1.0, 1.0).acos()
}

pub fn circle_extrusion_segments_for_radius(radius: f64, max_sagitta: f64) -> usize {
    let radius = radius.abs();
    if radius <= f64::EPSILON {
        return CIRCLE_EXTRUSION_SEGMENT_CHOICES[0];
    }
    let max_sagitta = if max_sagitta.is_finite() && max_sagitta > 0.0 {
        max_sagitta
    } else {
        DEFAULT_CIRCLE_EXTRUSION_MAX_SAGITTA
    };
    for segments in CIRCLE_EXTRUSION_SEGMENT_CHOICES {
        let sagitta = radius * (1.0 - (std::f64::consts::PI / segments as f64).cos());
        if sagitta <= max_sagitta {
            return segments;
        }
    }
    *CIRCLE_EXTRUSION_SEGMENT_CHOICES.last().unwrap()
}

impl Default for Mesh {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct MeshBuildOptions {
    pub batch_id: u16,
    pub color: [f32; 4],
}

pub fn parse_cartesian_point(index: &StepIndex, id: u32) -> Result<Vec3> {
    let entity = index
        .entity(id)
        .ok_or_else(|| anyhow!("missing point #{id}"))?;
    let nums = numbers_in(index.body(entity));
    if nums.len() < 2 {
        bail!("point #{id} has fewer than two coordinates");
    }
    Ok(Vec3::new(
        nums[0],
        nums[1],
        nums.get(2).copied().unwrap_or(0.0),
    ))
}

pub fn parse_direction(index: &StepIndex, id: u32) -> Result<Vec3> {
    let entity = index
        .entity(id)
        .ok_or_else(|| anyhow!("missing direction #{id}"))?;
    let nums = numbers_in(index.body(entity));
    if nums.len() < 2 {
        bail!("direction #{id} has fewer than two components");
    }
    Ok(Vec3::new(nums[0], nums[1], nums.get(2).copied().unwrap_or(0.0)).normalized())
}

pub fn axis2_placement_3d(index: &StepIndex, id: u32) -> Result<Mat4> {
    let entity = index
        .entity(id)
        .ok_or_else(|| anyhow!("missing axis placement #{id}"))?;
    let args = split_arguments(index.body(entity));
    let origin = args
        .first()
        .and_then(|arg| extract_first_ref(arg))
        .map(|ref_id| parse_cartesian_point(index, ref_id))
        .transpose()?
        .unwrap_or_default();
    let z = args
        .get(1)
        .and_then(|arg| extract_first_ref(arg))
        .map(|ref_id| parse_direction(index, ref_id))
        .transpose()?
        .unwrap_or_else(|| Vec3::new(0.0, 0.0, 1.0));
    let mut x = args
        .get(2)
        .and_then(|arg| extract_first_ref(arg))
        .map(|ref_id| parse_direction(index, ref_id))
        .transpose()?
        .unwrap_or_else(|| Vec3::new(1.0, 0.0, 0.0));
    let mut y = z.cross(x).normalized();
    if y.length() <= f64::EPSILON {
        x = Vec3::new(1.0, 0.0, 0.0);
        y = z.cross(x).normalized();
    }
    x = y.cross(z).normalized();
    Ok(Mat4::from_basis(origin, x, y, z.normalized()))
}

fn axis2_placement_2d(index: &StepIndex, id: u32) -> Result<Mat4> {
    let entity = index
        .entity(id)
        .ok_or_else(|| anyhow!("missing 2d axis placement #{id}"))?;
    let args = split_arguments(index.body(entity));
    let origin = args
        .first()
        .and_then(|arg| extract_first_ref(arg))
        .map(|ref_id| parse_cartesian_point(index, ref_id))
        .transpose()?
        .unwrap_or_default();
    let mut x = args
        .get(1)
        .and_then(|arg| extract_first_ref(arg))
        .map(|ref_id| parse_direction(index, ref_id))
        .transpose()?
        .unwrap_or_else(|| Vec3::new(1.0, 0.0, 0.0));
    x = Vec3::new(x.x, x.y, 0.0).normalized();
    if x.length() <= f64::EPSILON {
        x = Vec3::new(1.0, 0.0, 0.0);
    }
    let y = Vec3::new(-x.y, x.x, 0.0).normalized();
    Ok(Mat4::from_basis(
        Vec3::new(origin.x, origin.y, 0.0),
        x,
        y,
        Vec3::new(0.0, 0.0, 1.0),
    ))
}

pub fn local_placement_matrix(index: &StepIndex, id: u32) -> Result<Mat4> {
    fn inner(
        index: &StepIndex,
        id: u32,
        memo: &mut HashMap<u32, Mat4>,
        visiting: &mut Vec<u32>,
    ) -> Result<Mat4> {
        if let Some(value) = memo.get(&id) {
            return Ok(*value);
        }
        if visiting.contains(&id) {
            bail!("cyclic local placement at #{id}");
        }
        visiting.push(id);
        let entity = index
            .entity(id)
            .ok_or_else(|| anyhow!("missing local placement #{id}"))?;
        let args = split_arguments(index.body(entity));
        let parent = args
            .first()
            .and_then(|arg| extract_first_ref(arg))
            .map(|parent_id| inner(index, parent_id, memo, visiting))
            .transpose()?
            .unwrap_or_else(Mat4::identity);
        let relative = args
            .get(1)
            .and_then(|arg| extract_first_ref(arg))
            .map(|axis_id| axis2_placement_3d(index, axis_id))
            .transpose()?
            .unwrap_or_else(Mat4::identity);
        visiting.pop();
        let matrix = parent * relative;
        memo.insert(id, matrix);
        Ok(matrix)
    }

    inner(index, id, &mut HashMap::new(), &mut Vec::new())
}

pub fn cartesian_operator_3d(index: &StepIndex, id: u32) -> Result<Mat4> {
    let entity = index
        .entity(id)
        .ok_or_else(|| anyhow!("missing transformation operator #{id}"))?;
    let args = split_arguments(index.body(entity));
    let x = args
        .first()
        .and_then(|arg| extract_first_ref(arg))
        .map(|ref_id| parse_direction(index, ref_id))
        .transpose()?
        .unwrap_or_else(|| Vec3::new(1.0, 0.0, 0.0));
    let y = args
        .get(1)
        .and_then(|arg| extract_first_ref(arg))
        .map(|ref_id| parse_direction(index, ref_id))
        .transpose()?
        .unwrap_or_else(|| Vec3::new(0.0, 1.0, 0.0));
    let origin = args
        .get(2)
        .and_then(|arg| extract_first_ref(arg))
        .map(|ref_id| parse_cartesian_point(index, ref_id))
        .transpose()?
        .unwrap_or_default();
    let scale = args
        .get(3)
        .and_then(|arg| numbers_in(arg).first().copied())
        .unwrap_or(1.0);
    let z = args
        .get(4)
        .and_then(|arg| extract_first_ref(arg))
        .map(|ref_id| parse_direction(index, ref_id))
        .transpose()?
        .unwrap_or_else(|| x.cross(y).normalized());
    Ok(Mat4::from_basis(
        origin,
        x.normalized() * scale,
        y.normalized() * scale,
        z.normalized() * scale,
    ))
}

pub fn item_uses_projected_coordinates(index: &StepIndex, item_id: u32) -> bool {
    let mut stack = vec![item_id];
    let mut seen = HashMap::<u32, ()>::new();
    let mut visits = 0usize;

    while let Some(id) = stack.pop() {
        if seen.insert(id, ()).is_some() {
            continue;
        }
        visits += 1;
        if visits > 20_000 {
            return false;
        }
        let Some(entity) = index.entity(id) else {
            continue;
        };
        if entity.type_name == "IFCCARTESIANPOINT" {
            if let Ok(point) = parse_cartesian_point(index, id) {
                return point.x.abs() > 10_000.0 && point.y.abs() > 10_000.0;
            }
            return false;
        }
        let mut refs = extract_refs(index.body(entity));
        refs.reverse();
        stack.extend(refs);
    }

    false
}

pub fn mesh_faceted_brep(
    index: &StepIndex,
    brep_id: u32,
    transform: &Mat4,
    options: MeshBuildOptions,
) -> Result<Mesh> {
    let brep = index
        .entity(brep_id)
        .ok_or_else(|| anyhow!("missing faceted brep #{brep_id}"))?;
    let shell_id = extract_first_ref(index.body(brep))
        .ok_or_else(|| anyhow!("faceted brep #{brep_id} has no shell"))?;
    mesh_shell(index, shell_id, transform, options)
}

pub fn mesh_shell_based_surface_model(
    index: &StepIndex,
    surface_model_id: u32,
    transform: &Mat4,
    options: MeshBuildOptions,
) -> Result<Mesh> {
    let surface_model = index
        .entity(surface_model_id)
        .ok_or_else(|| anyhow!("missing shell based surface model #{surface_model_id}"))?;
    let shell_ids = extract_refs(index.body(surface_model));
    let mut mesh = Mesh::new();
    for shell_id in shell_ids {
        let shell_mesh = mesh_shell(index, shell_id, transform, options)?;
        mesh.append_with_batch(&shell_mesh, options.batch_id);
    }
    Ok(mesh)
}

pub fn mesh_face_based_surface_model(
    index: &StepIndex,
    surface_model_id: u32,
    transform: &Mat4,
    options: MeshBuildOptions,
) -> Result<Mesh> {
    let surface_model = index
        .entity(surface_model_id)
        .ok_or_else(|| anyhow!("missing face based surface model #{surface_model_id}"))?;
    let face_set_ids = extract_refs(index.body(surface_model));
    let mut mesh = Mesh::new();
    for face_set_id in face_set_ids {
        let face_set_mesh = mesh_shell(index, face_set_id, transform, options)?;
        mesh.append_with_batch(&face_set_mesh, options.batch_id);
    }
    Ok(mesh)
}

pub fn mesh_extruded_area_solid(
    index: &StepIndex,
    solid_id: u32,
    transform: &Mat4,
    options: MeshBuildOptions,
) -> Result<Mesh> {
    let solid = index
        .entity(solid_id)
        .ok_or_else(|| anyhow!("missing extruded area solid #{solid_id}"))?;
    let args = split_arguments(index.body(solid));
    let profile_id = args
        .first()
        .and_then(|arg| extract_first_ref(arg))
        .ok_or_else(|| anyhow!("extruded area solid #{solid_id} has no swept area"))?;
    let position = args
        .get(1)
        .and_then(|arg| extract_first_ref(arg))
        .map(|id| axis2_placement_3d(index, id))
        .transpose()?
        .unwrap_or_else(Mat4::identity);
    let direction = args
        .get(2)
        .and_then(|arg| extract_first_ref(arg))
        .map(|id| parse_direction(index, id))
        .transpose()?
        .unwrap_or_else(|| Vec3::new(0.0, 0.0, 1.0));
    let depth = args
        .get(3)
        .and_then(|arg| numbers_in(arg).first().copied())
        .unwrap_or(0.0);
    if depth <= f64::EPSILON {
        return Ok(Mesh::new());
    }

    let profile = index
        .entity(profile_id)
        .ok_or_else(|| anyhow!("missing swept area profile #{profile_id}"))?;
    if profile.type_name != "IFCCIRCLEPROFILEDEF" {
        return mesh_arbitrary_profile_extrusion(
            index,
            profile_id,
            &(*transform * position),
            direction.normalized() * depth,
            options,
        );
    }

    mesh_circle_extrusion(
        index,
        profile_id,
        &(*transform * position),
        direction.normalized() * depth,
        options,
    )
}

pub fn mesh_shell(
    index: &StepIndex,
    shell_id: u32,
    transform: &Mat4,
    options: MeshBuildOptions,
) -> Result<Mesh> {
    let shell = index
        .entity(shell_id)
        .ok_or_else(|| anyhow!("missing shell #{shell_id}"))?;
    let face_ids = extract_refs(index.body(shell));
    let mut mesh = Mesh::new();

    for face_id in face_ids {
        let Some(face) = index.entity(face_id) else {
            continue;
        };
        let bound_ids = extract_refs(index.body(face));
        let mut chosen_loop = None;
        for bound_id in &bound_ids {
            let Some(bound) = index.entity(*bound_id) else {
                continue;
            };
            if bound.type_name == "IFCFACEOUTERBOUND" {
                chosen_loop = extract_first_ref(index.body(bound));
                break;
            }
            if chosen_loop.is_none() {
                chosen_loop = extract_first_ref(index.body(bound));
            }
        }
        let Some(loop_id) = chosen_loop else {
            continue;
        };
        let Some(poly_loop) = index.entity(loop_id) else {
            continue;
        };
        let point_ids = extract_refs(index.body(poly_loop));
        if point_ids.len() < 3 {
            continue;
        }
        let mut points = Vec::with_capacity(point_ids.len());
        for point_id in point_ids {
            points.push(transform.transform_point(parse_cartesian_point(index, point_id)?));
        }
        append_planar_polygon(&mut mesh, &points, options.batch_id, options.color);
    }

    Ok(mesh)
}

fn append_planar_polygon(mesh: &mut Mesh, points: &[Vec3], batch_id: u16, color: [f32; 4]) {
    let points = clean_polygon_points(points);
    if points.len() < 3 {
        return;
    }
    if points.len() == 3 {
        append_triangle(mesh, points[0], points[1], points[2], batch_id, color);
        return;
    }

    let projected = project_polygon_points(&points);
    let area = signed_area_2d(&projected);
    if area.abs() <= POLYGON_TRIANGULATION_EPSILON
        || is_convex_polygon_2d(&projected, area.signum())
    {
        append_fan(mesh, &points, batch_id, color);
        return;
    }

    if !append_ear_clipped_polygon(mesh, &points, &projected, area.signum(), batch_id, color) {
        append_fan(mesh, &points, batch_id, color);
    }
}

fn clean_polygon_points(points: &[Vec3]) -> Vec<Vec3> {
    let mut cleaned = Vec::with_capacity(points.len());
    for point in points {
        if cleaned
            .last()
            .is_none_or(|last| (*point - *last).length() > POLYGON_TRIANGULATION_EPSILON)
        {
            cleaned.push(*point);
        }
    }
    if cleaned.len() > 1
        && (cleaned[0] - cleaned[cleaned.len() - 1]).length() <= POLYGON_TRIANGULATION_EPSILON
    {
        cleaned.pop();
    }
    cleaned
}

fn project_polygon_points(points: &[Vec3]) -> Vec<Vec2> {
    let normal = polygon_normal(points);
    let abs_x = normal.x.abs();
    let abs_y = normal.y.abs();
    let abs_z = normal.z.abs();

    points
        .iter()
        .map(|point| {
            if abs_x >= abs_y && abs_x >= abs_z {
                Vec2 {
                    x: point.y,
                    y: point.z,
                }
            } else if abs_y >= abs_z {
                Vec2 {
                    x: point.x,
                    y: point.z,
                }
            } else {
                Vec2 {
                    x: point.x,
                    y: point.y,
                }
            }
        })
        .collect()
}

fn polygon_normal(points: &[Vec3]) -> Vec3 {
    let mut normal = Vec3::default();
    for i in 0..points.len() {
        let current = points[i];
        let next = points[(i + 1) % points.len()];
        normal.x += (current.y - next.y) * (current.z + next.z);
        normal.y += (current.z - next.z) * (current.x + next.x);
        normal.z += (current.x - next.x) * (current.y + next.y);
    }
    normal
}

fn signed_area_2d(points: &[Vec2]) -> f64 {
    let mut area = 0.0;
    for i in 0..points.len() {
        let current = points[i];
        let next = points[(i + 1) % points.len()];
        area += current.x * next.y - next.x * current.y;
    }
    area * 0.5
}

fn is_convex_polygon_2d(points: &[Vec2], orientation: f64) -> bool {
    if orientation.abs() <= POLYGON_TRIANGULATION_EPSILON {
        return true;
    }
    for i in 0..points.len() {
        let prev = points[(i + points.len() - 1) % points.len()];
        let curr = points[i];
        let next = points[(i + 1) % points.len()];
        let turn = orient_2d(prev, curr, next) * orientation;
        if turn < -POLYGON_TRIANGULATION_EPSILON {
            return false;
        }
    }
    true
}

fn append_ear_clipped_polygon(
    mesh: &mut Mesh,
    points: &[Vec3],
    projected: &[Vec2],
    orientation: f64,
    batch_id: u16,
    color: [f32; 4],
) -> bool {
    if orientation.abs() <= POLYGON_TRIANGULATION_EPSILON {
        return false;
    }

    let mut remaining: Vec<usize> = (0..points.len()).collect();
    let mut guard = 0usize;
    while remaining.len() > 3 {
        let len = remaining.len();
        let mut clipped = false;
        for cursor in 0..len {
            let prev = remaining[(cursor + len - 1) % len];
            let curr = remaining[cursor];
            let next = remaining[(cursor + 1) % len];
            if !is_ear_candidate(projected, &remaining, prev, curr, next, orientation) {
                continue;
            }

            append_triangle(
                mesh,
                points[prev],
                points[curr],
                points[next],
                batch_id,
                color,
            );
            remaining.remove(cursor);
            clipped = true;
            break;
        }

        if !clipped {
            return false;
        }
        guard += 1;
        if guard > points.len() * points.len() {
            return false;
        }
    }

    append_triangle(
        mesh,
        points[remaining[0]],
        points[remaining[1]],
        points[remaining[2]],
        batch_id,
        color,
    );
    true
}

fn is_ear_candidate(
    projected: &[Vec2],
    remaining: &[usize],
    prev: usize,
    curr: usize,
    next: usize,
    orientation: f64,
) -> bool {
    let a = projected[prev];
    let b = projected[curr];
    let c = projected[next];
    if orient_2d(a, b, c) * orientation <= POLYGON_TRIANGULATION_EPSILON {
        return false;
    }

    for candidate in remaining {
        if *candidate == prev || *candidate == curr || *candidate == next {
            continue;
        }
        if point_strictly_inside_triangle_2d(projected[*candidate], a, b, c, orientation) {
            return false;
        }
    }
    true
}

fn point_strictly_inside_triangle_2d(p: Vec2, a: Vec2, b: Vec2, c: Vec2, orientation: f64) -> bool {
    let ab = orient_2d(a, b, p) * orientation;
    let bc = orient_2d(b, c, p) * orientation;
    let ca = orient_2d(c, a, p) * orientation;
    ab > POLYGON_TRIANGULATION_EPSILON
        && bc > POLYGON_TRIANGULATION_EPSILON
        && ca > POLYGON_TRIANGULATION_EPSILON
}

fn orient_2d(a: Vec2, b: Vec2, c: Vec2) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

fn mesh_arbitrary_profile_extrusion(
    index: &StepIndex,
    profile_id: u32,
    transform: &Mat4,
    extrusion: Vec3,
    options: MeshBuildOptions,
) -> Result<Mesh> {
    let profile = index
        .entity(profile_id)
        .ok_or_else(|| anyhow!("missing arbitrary profile #{profile_id}"))?;
    if !matches!(
        profile.type_name.as_str(),
        "IFCARBITRARYCLOSEDPROFILEDEF" | "IFCARBITRARYPROFILEDEFWITHVOIDS"
    ) {
        return Ok(Mesh::new());
    }
    let args = split_arguments(index.body(profile));
    let outer_curve_id = args
        .get(2)
        .and_then(|arg| extract_first_ref(arg))
        .ok_or_else(|| anyhow!("arbitrary profile #{profile_id} has no outer curve"))?;
    let mut outer = profile_polyline_points(index, outer_curve_id)?;
    if outer.len() < 3 {
        return Ok(Mesh::new());
    }
    ensure_loop_orientation(&mut outer, true);

    let mut holes = Vec::new();
    if profile.type_name == "IFCARBITRARYPROFILEDEFWITHVOIDS" {
        for hole_id in args.get(3).map(|arg| extract_refs(arg)).unwrap_or_default() {
            let mut hole = profile_polyline_points(index, hole_id)?;
            if hole.len() >= 3 {
                ensure_loop_orientation(&mut hole, false);
                holes.push(hole);
            }
        }
    }

    let cap_polygon = bridge_profile_holes(&outer, &holes);
    let top_cap: Vec<Vec3> = cap_polygon
        .iter()
        .map(|point| transform.transform_point(*point + extrusion))
        .collect();
    let mut bottom_cap: Vec<Vec3> = cap_polygon
        .iter()
        .rev()
        .map(|point| transform.transform_point(*point))
        .collect();

    let mut mesh = Mesh::new();
    append_planar_polygon(&mut mesh, &top_cap, options.batch_id, options.color);
    append_planar_polygon(&mut mesh, &bottom_cap, options.batch_id, options.color);
    append_extrusion_side_faces(&mut mesh, transform, &outer, extrusion, options);
    for hole in &holes {
        append_extrusion_side_faces(&mut mesh, transform, hole, extrusion, options);
    }
    bottom_cap.clear();
    Ok(mesh)
}

fn profile_polyline_points(index: &StepIndex, curve_id: u32) -> Result<Vec<Vec3>> {
    let curve = index
        .entity(curve_id)
        .ok_or_else(|| anyhow!("missing profile curve #{curve_id}"))?;
    if curve.type_name != "IFCPOLYLINE" {
        return Ok(Vec::new());
    }
    let mut points = Vec::new();
    for point_id in extract_refs(index.body(curve)) {
        let point = parse_cartesian_point(index, point_id)?;
        points.push(Vec3::new(point.x, point.y, 0.0));
    }
    Ok(clean_polygon_points(&points))
}

fn ensure_loop_orientation(points: &mut [Vec3], want_ccw: bool) {
    let ccw = signed_area_xy(points) > 0.0;
    if ccw != want_ccw {
        points.reverse();
    }
}

fn signed_area_xy(points: &[Vec3]) -> f64 {
    let projected: Vec<Vec2> = points
        .iter()
        .map(|point| Vec2 {
            x: point.x,
            y: point.y,
        })
        .collect();
    signed_area_2d(&projected)
}

fn bridge_profile_holes(outer: &[Vec3], holes: &[Vec<Vec3>]) -> Vec<Vec3> {
    let mut polygon = outer.to_vec();
    for hole in holes {
        if hole.len() < 3 {
            continue;
        }
        let hole_index = rightmost_vertex_index(hole);
        let hole_point = hole[hole_index];
        let outer_index = visible_bridge_vertex_index(&polygon, hole, hole_point)
            .unwrap_or_else(|| nearest_vertex_index(&polygon, hole_point));

        let mut bridged = Vec::with_capacity(polygon.len() + hole.len() + 3);
        bridged.extend_from_slice(&polygon[..=outer_index]);
        bridged.push(hole_point);
        for offset in 1..=hole.len() {
            bridged.push(hole[(hole_index + offset) % hole.len()]);
        }
        bridged.push(polygon[outer_index]);
        if outer_index + 1 < polygon.len() {
            bridged.extend_from_slice(&polygon[outer_index + 1..]);
        }
        polygon = bridged;
    }
    polygon
}

fn rightmost_vertex_index(points: &[Vec3]) -> usize {
    points
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| {
            a.x.partial_cmp(&b.x)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.y.partial_cmp(&a.y).unwrap_or(std::cmp::Ordering::Equal))
        })
        .map(|(index, _)| index)
        .unwrap_or(0)
}

fn nearest_vertex_index(points: &[Vec3], target: Vec3) -> usize {
    points
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            distance_squared_xy(**a, target)
                .partial_cmp(&distance_squared_xy(**b, target))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(index, _)| index)
        .unwrap_or(0)
}

fn visible_bridge_vertex_index(polygon: &[Vec3], hole: &[Vec3], hole_point: Vec3) -> Option<usize> {
    polygon
        .iter()
        .enumerate()
        .filter(|(_, point)| bridge_is_visible(polygon, hole, hole_point, **point))
        .min_by(|(_, a), (_, b)| {
            distance_squared_xy(**a, hole_point)
                .partial_cmp(&distance_squared_xy(**b, hole_point))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(index, _)| index)
}

fn bridge_is_visible(polygon: &[Vec3], hole: &[Vec3], a: Vec3, b: Vec3) -> bool {
    for loop_points in [polygon, hole] {
        for i in 0..loop_points.len() {
            let c = loop_points[i];
            let d = loop_points[(i + 1) % loop_points.len()];
            if same_xy(a, c) || same_xy(a, d) || same_xy(b, c) || same_xy(b, d) {
                continue;
            }
            if segments_intersect_xy(a, b, c, d) {
                return false;
            }
        }
    }
    true
}

fn append_extrusion_side_faces(
    mesh: &mut Mesh,
    transform: &Mat4,
    loop_points: &[Vec3],
    extrusion: Vec3,
    options: MeshBuildOptions,
) {
    for i in 0..loop_points.len() {
        let j = (i + 1) % loop_points.len();
        let base_i = transform.transform_point(loop_points[i]);
        let base_j = transform.transform_point(loop_points[j]);
        let top_i = transform.transform_point(loop_points[i] + extrusion);
        let top_j = transform.transform_point(loop_points[j] + extrusion);
        append_triangle(mesh, base_i, base_j, top_j, options.batch_id, options.color);
        append_triangle(mesh, base_i, top_j, top_i, options.batch_id, options.color);
    }
}

fn distance_squared_xy(a: Vec3, b: Vec3) -> f64 {
    let dx = a.x - b.x;
    let dy = a.y - b.y;
    dx * dx + dy * dy
}

fn same_xy(a: Vec3, b: Vec3) -> bool {
    (a.x - b.x).abs() <= POLYGON_TRIANGULATION_EPSILON
        && (a.y - b.y).abs() <= POLYGON_TRIANGULATION_EPSILON
}

fn segments_intersect_xy(a: Vec3, b: Vec3, c: Vec3, d: Vec3) -> bool {
    let a2 = Vec2 { x: a.x, y: a.y };
    let b2 = Vec2 { x: b.x, y: b.y };
    let c2 = Vec2 { x: c.x, y: c.y };
    let d2 = Vec2 { x: d.x, y: d.y };
    let ab_c = orient_2d(a2, b2, c2);
    let ab_d = orient_2d(a2, b2, d2);
    let cd_a = orient_2d(c2, d2, a2);
    let cd_b = orient_2d(c2, d2, b2);

    if ab_c.abs() <= POLYGON_TRIANGULATION_EPSILON && point_on_segment_xy(c, a, b) {
        return true;
    }
    if ab_d.abs() <= POLYGON_TRIANGULATION_EPSILON && point_on_segment_xy(d, a, b) {
        return true;
    }
    if cd_a.abs() <= POLYGON_TRIANGULATION_EPSILON && point_on_segment_xy(a, c, d) {
        return true;
    }
    if cd_b.abs() <= POLYGON_TRIANGULATION_EPSILON && point_on_segment_xy(b, c, d) {
        return true;
    }

    (ab_c > 0.0) != (ab_d > 0.0) && (cd_a > 0.0) != (cd_b > 0.0)
}

fn point_on_segment_xy(point: Vec3, a: Vec3, b: Vec3) -> bool {
    point.x >= a.x.min(b.x) - POLYGON_TRIANGULATION_EPSILON
        && point.x <= a.x.max(b.x) + POLYGON_TRIANGULATION_EPSILON
        && point.y >= a.y.min(b.y) - POLYGON_TRIANGULATION_EPSILON
        && point.y <= a.y.max(b.y) + POLYGON_TRIANGULATION_EPSILON
}

fn append_fan(mesh: &mut Mesh, points: &[Vec3], batch_id: u16, color: [f32; 4]) {
    let first = points[0];
    for i in 1..points.len() - 1 {
        append_triangle(mesh, first, points[i], points[i + 1], batch_id, color);
    }
}

fn mesh_circle_extrusion(
    index: &StepIndex,
    profile_id: u32,
    transform: &Mat4,
    extrusion: Vec3,
    options: MeshBuildOptions,
) -> Result<Mesh> {
    let profile = index
        .entity(profile_id)
        .ok_or_else(|| anyhow!("missing circle profile #{profile_id}"))?;
    let args = split_arguments(index.body(profile));
    let radius = args
        .get(3)
        .and_then(|arg| numbers_in(arg).first().copied())
        .unwrap_or(0.0);
    if radius <= f64::EPSILON {
        return Ok(Mesh::new());
    }
    let profile_position = args
        .get(2)
        .and_then(|arg| extract_first_ref(arg))
        .map(|id| axis2_placement_2d(index, id))
        .transpose()?
        .unwrap_or_else(Mat4::identity);

    let segments =
        circle_extrusion_segments_for_radius(radius, DEFAULT_CIRCLE_EXTRUSION_MAX_SAGITTA);
    let mut local_points = Vec::with_capacity(segments);
    for index in 0..segments {
        let angle = std::f64::consts::TAU * index as f64 / segments as f64;
        local_points.push(profile_position.transform_point(Vec3::new(
            radius * angle.cos(),
            radius * angle.sin(),
            0.0,
        )));
    }
    let local_center = profile_position.transform_point(Vec3::new(0.0, 0.0, 0.0));
    let base_center = transform.transform_point(local_center);
    let top_center = transform.transform_point(local_center + extrusion);
    let base: Vec<Vec3> = local_points
        .iter()
        .map(|point| transform.transform_point(*point))
        .collect();
    let top: Vec<Vec3> = local_points
        .iter()
        .map(|point| transform.transform_point(*point + extrusion))
        .collect();

    let mut mesh = Mesh::new();
    for i in 0..segments {
        let j = (i + 1) % segments;
        append_triangle(
            &mut mesh,
            base[i],
            base[j],
            top[j],
            options.batch_id,
            options.color,
        );
        append_triangle(
            &mut mesh,
            base[i],
            top[j],
            top[i],
            options.batch_id,
            options.color,
        );
        append_triangle(
            &mut mesh,
            base_center,
            base[j],
            base[i],
            options.batch_id,
            options.color,
        );
        append_triangle(
            &mut mesh,
            top_center,
            top[i],
            top[j],
            options.batch_id,
            options.color,
        );
    }
    Ok(mesh)
}

fn append_triangle(mesh: &mut Mesh, a: Vec3, b: Vec3, c: Vec3, batch_id: u16, color: [f32; 4]) {
    let normal = (b - a).cross(c - a).normalized();
    if normal.length() <= f64::EPSILON {
        return;
    }
    for p in [a, b, c] {
        mesh.positions.push(p.to_array());
        mesh.normals.push(normal.to_array());
        mesh.colors.push(color);
        mesh.batch_ids.push(batch_id);
        mesh.item_ids.push(0);
        mesh.bounds.include(p);
    }
}
