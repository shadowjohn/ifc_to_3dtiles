use std::{f64::consts::TAU, path::Path};

use acadrust::{Color, DwgReadOptions, DwgReader, EntityType, Vector3, types::Matrix3};
use anyhow::{Result, ensure};
use serde_json::json;

use super::{Feature, Point, Scene};

pub(super) fn read(input: &Path, vertex_limit: usize) -> Result<Scene> {
    let options = DwgReadOptions::default()
        .without_roundtrip_data()
        .with_deferred_solid_reference_point()
        .with_max_section_bytes(256 * 1024 * 1024)
        .with_max_decompressed_bytes(512 * 1024 * 1024)
        .with_mesh_limits(2_000_000, 8_000_000);
    let outcome = DwgReader::from_file_with_options(input, options)?.read_with_stats()?;
    let doc = outcome.document;
    let stats = outcome.stats;
    let scale = match doc.header.insertion_units {
        1 => Some(0.0254),
        2 => Some(0.3048),
        3 => Some(1609.344),
        4 => Some(0.001),
        5 => Some(0.01),
        6 => Some(1.),
        7 => Some(1000.),
        10 => Some(0.9144),
        13 => Some(1e-6),
        14 => Some(0.1),
        15 => Some(10.),
        16 => Some(100.),
        21 => Some(1200. / 3937.),
        _ => None,
    };
    let units_to_meters = scale.unwrap_or(1.);
    let mut preview = Preview {
        doc: &doc,
        units_to_meters,
        features: Vec::new(),
        vertex_count: 0,
        vertex_limit,
        instances: 0,
        shade_solids: true,
    };
    // Reuse the parsed document when shading would make an otherwise
    // viewable drawing too large. Never silently drop the last entities.
    let model_count = match preview.collect_model() {
        Err(_)
            if vertex_limit == super::MAX_VERTICES
                && preview.vertex_count > vertex_limit
                && preview.features.iter().any(|f| !f.normals.is_empty()) =>
        {
            preview.features.clear();
            preview.vertex_count = 0;
            preview.instances = 0;
            preview.shade_solids = false;
            preview.collect_model()?
        }
        result => result?,
    };
    let layers = doc.layers.iter().map(|l| {
        json!({"name":l.name,"visible":l.is_visible(),"aci":l.color.index(),"color_rgb":l.color.rgb()})
    }).collect::<Vec<_>>();
    let metadata = json!({"reader":"acadrust","version":stats.source_version,
        "insertion_units":doc.header.insertion_units,"unit_assumed":scale.is_none(),
        "source_records":stats.source_records,"skipped_source_records":stats.skipped_source_records,
        "diagnostic_count":stats.diagnostics.len(),"layers":layers,"space":"model",
        "model_count":model_count,"expanded_inserts":preview.instances,
        "solid_wireframe_budget_fallback": !preview.shade_solids,
        "coordinates":"WCS","angle_unit":"radians","curve_tolerance_m":0.001});
    Ok(Scene {
        metadata,
        features: preview.features,
        units_to_meters,
    })
}

struct Preview<'a> {
    doc: &'a acadrust::CadDocument,
    units_to_meters: f64,
    features: Vec<Feature>,
    vertex_count: usize,
    vertex_limit: usize,
    instances: usize,
    shade_solids: bool,
}

impl Preview<'_> {
    fn collect_model(&mut self) -> Result<usize> {
        let mut model_count = 0;
        for e in self.doc.model_space_entities() {
            model_count += 1;
            self.visit(e, format!("{:X}", e.common().handle), 0)?;
        }
        Ok(model_count)
    }

    fn visit(&mut self, e: &EntityType, handle: String, depth: usize) -> Result<()> {
        ensure!(
            self.instances + self.features.len() < 250_000,
            "DWG block expansion limit exceeded"
        );
        let c = e.common();
        let layer = self.doc.layers.get(&c.layer);
        let (rgb, source) = color(c.color, layer.map(|l| l.color));
        let mut f = Feature {
            handle,
            kind: e.as_entity().entity_type().into(),
            layer: c.layer.clone(),
            color_rgb: rgb,
            color_source: source,
            ..Default::default()
        };
        if c.invisible || layer.is_some_and(|l| !l.is_visible()) {
            f.details = json!({"hidden":true});
        } else if let EntityType::Insert(i) = e {
            // Exploded members lose their database handles. Keep a unique instance
            // path and let the reader resolve placement and ByBlock inheritance.
            if depth < 12
                && self
                    .doc
                    .block_records
                    .get(&i.block_name)
                    .is_some_and(|b| b.entity_handles.len() <= 50_000)
            {
                let children = i.explode_from_document(self.doc);
                if !children.is_empty() {
                    self.instances += 1;
                    for (index, child) in children.iter().enumerate() {
                        self.visit(child, format!("{}/{index}", f.handle), depth + 1)?;
                    }
                    return Ok(());
                }
            }
            f.details = json!({"unsupported":true,"block":i.block_name});
        } else {
            geometry(e, &mut f, self.units_to_meters, self.shade_solids)?;
        }
        self.vertex_count += f.segments.len() * 2 + f.triangles.len() * 3;
        self.features.push(f);
        ensure!(
            self.vertex_count <= self.vertex_limit,
            "DWG geometry exceeds {} vertices",
            self.vertex_limit
        );
        Ok(())
    }
}

fn color(value: Color, layer: Option<Color>) -> ([u8; 3], String) {
    let (source, resolved) = match value {
        Color::ByLayer => ("layer", layer),
        _ => ("entity", Some(value)),
    };
    match resolved.and_then(|c| c.rgb()) {
        Some((r, g, b)) => ([r, g, b], source.into()),
        None => ([255, 255, 255], "fallback".into()),
    }
}

fn xyz(p: Vector3) -> Point {
    [p.x, p.y, p.z]
}

fn geometry(e: &EntityType, f: &mut Feature, scale: f64, shade_solids: bool) -> Result<()> {
    match e {
        EntityType::Line(l) => {
            let edge = [xyz(l.start), xyz(l.end)];
            f.segments.push(edge);
            f.details = json!({"vertices":edge});
        }
        EntityType::Arc(a) => {
            let sweep = a.sweep_angle();
            arc(f, a.radius * scale, sweep, |t| {
                xyz(a.point_at_angle_wcs(a.start_angle + t * sweep))
            })?;
            f.details = json!({"vertices":[xyz(a.start_point_wcs()),xyz(a.end_point_wcs())],
                "center_wcs":xyz(a.center_wcs()),"normal":xyz(a.normal),"radius":a.radius,
                "start_angle":a.start_angle,"end_angle":a.end_angle});
        }
        EntityType::Circle(c) => {
            arc(f, c.radius * scale, TAU, |t| {
                xyz(c.point_at_angle_wcs(TAU * t))
            })?;
            f.details =
                json!({"center_wcs":xyz(c.center_wcs()),"normal":xyz(c.normal),"radius":c.radius});
        }
        EntityType::LwPolyline(p) => planar(
            f,
            p.normal,
            p.elevation,
            p.is_closed,
            scale,
            p.vertices
                .iter()
                .map(|v| [v.location.x, v.location.y, v.bulge])
                .collect(),
        )?,
        EntityType::Polyline2D(p) => planar(
            f,
            p.normal,
            p.elevation,
            p.is_closed(),
            scale,
            p.vertices
                .iter()
                .map(|v| [v.location.x, v.location.y, v.bulge])
                .collect(),
        )?,
        EntityType::Polyline(p) => path(
            f,
            p.vertices.iter().map(|v| xyz(v.location)).collect(),
            p.is_closed(),
        ),
        EntityType::Polyline3D(p) => path(
            f,
            p.vertices.iter().map(|v| xyz(v.position)).collect(),
            p.is_closed(),
        ),
        EntityType::Solid3D(s) => super::solid::draw(s, f, scale, shade_solids),
        EntityType::Ellipse(el) => {
            let mut sweep = el.end_parameter - el.start_parameter;
            if sweep < 0. {
                sweep += TAU;
            }
            let minor =
                el.normal.cross(&el.major_axis) * (el.minor_axis_ratio / el.normal.length());
            arc(f, el.major_axis_length() * scale, sweep, |t| {
                let (sin, cos) = (el.start_parameter + t * sweep).sin_cos();
                xyz(el.center + el.major_axis * cos + minor * sin)
            })?;
        }
        EntityType::PolyfaceMesh(mesh) => {
            let mut partial = false;
            for face in &mesh.faces {
                // Negative indices suppress the edge line, not the face.
                let point = |i: i16| mesh.vertex(i.checked_abs()?).map(|v| xyz(v.location));
                let [Some(a), Some(b), Some(c)] =
                    [face.index1, face.index2, face.index3].map(point)
                else {
                    partial = true;
                    continue;
                };
                f.triangles.push([a, b, c]);
                if face.index4 != 0 {
                    if let Some(d) = point(face.index4) {
                        if d != c && d != a {
                            f.triangles.push([a, c, d]);
                        }
                    } else {
                        partial = true;
                    }
                }
                partial |= face
                    .color
                    .is_some_and(|v| v != Color::ByLayer && v != Color::ByBlock);
            }
            f.details = json!({"faces":mesh.faces.len(),"partial":partial});
        }
        EntityType::Face3D(face) => {
            let [a, b, c, d] = [
                face.first_corner,
                face.second_corner,
                face.third_corner,
                face.fourth_corner,
            ]
            .map(xyz);
            f.triangles.push([a, b, c]);
            if !face.is_triangle() {
                f.triangles.push([a, c, d]);
            }
        }
        _ => f.details = json!({"unsupported":true}),
    }
    Ok(())
}

fn path(f: &mut Feature, points: Vec<Point>, closed: bool) {
    for pair in points.windows(2) {
        f.segments.push([pair[0], pair[1]]);
    }
    if closed && points.len() > 1 {
        f.segments.push([points[points.len() - 1], points[0]]);
    }
    f.details = json!({"vertices":points,"closed":closed});
}

fn arc(f: &mut Feature, radius_m: f64, sweep: f64, point: impl Fn(f64) -> Point) -> Result<()> {
    ensure!(
        radius_m.is_finite() && radius_m > 0. && sweep.is_finite(),
        "Invalid curve {}",
        f.handle
    );
    if sweep == 0. {
        return Ok(());
    }
    let step = (2. * (1. - 0.001 / radius_m).clamp(-1., 1.).acos()).min(5f64.to_radians());
    let n = (sweep.abs() / step).ceil().clamp(1., 8192.) as usize;
    ensure!(
        f.segments.len() + n <= 6_000_000,
        "Too many DWG curve segments"
    );
    let mut previous = point(0.);
    for i in 1..=n {
        let next = point(i as f64 / n as f64);
        f.segments.push([previous, next]);
        previous = next;
    }
    Ok(())
}

// Vertices and bulges live in the polyline plane, which may be almost vertical.
fn planar(
    f: &mut Feature,
    normal: Vector3,
    elevation: f64,
    closed: bool,
    scale: f64,
    xyb: Vec<Point>,
) -> Result<()> {
    let basis = Matrix3::arbitrary_axis(normal);
    let world = |x, y| xyz(basis * Vector3::new(x, y, elevation));
    let points = xyb.iter().map(|&[x, y, _]| world(x, y)).collect::<Vec<_>>();
    let bulges = xyb.iter().map(|v| v[2]).collect::<Vec<_>>();
    f.details = json!({"normal":xyz(normal),"elevation":elevation,"closed":closed,
        "vertices":points,"bulges":bulges});
    if points.len() < 2 {
        return Ok(());
    }
    for i in 0..(points.len() - usize::from(!closed)) {
        let j = (i + 1) % points.len();
        let [x, y, b] = xyb[i];
        let dx = xyb[j][0] - x;
        let dy = xyb[j][1] - y;
        let chord = dx.hypot(dy);
        if chord == 0. {
            continue;
        }
        if b.abs() < 1e-10 {
            f.segments.push([points[i], points[j]]);
            continue;
        }
        let k = (1. - b * b) / (4. * b);
        let cx = x + dx * 0.5 - dy * k;
        let cy = y + dy * 0.5 + dx * k;
        let start = (y - cy).atan2(x - cx);
        let sweep = 4. * b.atan();
        let radius = chord * (1. + b * b) / (4. * b.abs());
        arc(f, radius * scale, sweep, |t| {
            if t == 0. {
                return points[i];
            }
            if t == 1. {
                return points[j];
            }
            let (sin, cos) = (start + t * sweep).sin_cos();
            world(cx + radius * cos, cy + radius * sin)
        })?;
    }
    Ok(())
}
