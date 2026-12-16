//! Read native V8 model coordinates, retaining source IDs for grouped graphics.
//! No external references are opened.
use std::{collections::BTreeMap, f64::consts::TAU, fs, path::Path};

use anyhow::{Context, Result, ensure};
use ezdgn_core::{V8Document, V8Element, V8ElementData as Data, V8Point, decode_v8_linkages};
use serde_json::json;

use super::{Feature, Point, Scene};

struct Level {
    name: String,
    color: u32,
}

fn levels(doc: &V8Document) -> BTreeMap<u32, Level> {
    // ezdgn docs/v8/FORMAT_NOTES.md, "Level table entries". The level
    // number displayed to users is not necessarily the ID in the element.
    let mut levels = BTreeMap::new();
    for raw in doc.raw.named_pages.iter().flat_map(|p| &p.objects) {
        if raw.element_type != 95 || raw.level != Some(1) {
            continue;
        }
        let data = raw.primary_bytes();
        let word = |i: usize| -> Option<u32> {
            Some(u32::from_le_bytes(data.get(i..i + 4)?.try_into().ok()?))
        };
        let (Some(id), Some(color)) = (word(0x20), word(0x48)) else {
            continue;
        };
        let name = decode_v8_linkages(raw.attribute_bytes(), Default::default(), "level")
            .unwrap_or_default()
            .into_iter()
            .find(|link| link.property_id == Some(1))
            .and_then(|link| link.property_text)
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| format!("Level {id}"));
        levels.insert(id, Level { name, color });
    }
    levels
}

// These are preview defaults only. An index, including one inherited from a
// level, does not prove the RGB of the active MicroStation color table.
fn preview_color(index: u32, level: Option<&Level>) -> ([u8; 3], &'static str) {
    let (resolved, source) = if index == u32::MAX {
        (level.map(|l| l.color), "fallback_dgn_level_index")
    } else {
        (Some(index), "fallback_dgn_element_index")
    };
    let color = match resolved {
        Some(0) => [255, 255, 255],
        Some(1) => [0, 0, 255],
        Some(2) => [0, 255, 0],
        Some(3) => [255, 0, 0],
        Some(4) => [255, 255, 0],
        Some(5) => [255, 0, 255],
        Some(6) => [255, 127, 0],
        Some(7) => [0, 255, 255],
        Some(8) => [64, 64, 64],
        Some(9) => [192, 192, 192],
        // Approximate additional indices from paired V8 / DWG exports.
        // The active project palette can differ.
        Some(17) => [91, 91, 91],
        Some(96) => [0, 0, 127],
        Some(192) => [66, 76, 38],
        _ => return ([178, 187, 197], "fallback_unresolved_dgn_color"),
    };
    (color, source)
}

fn unit_scale(unit: Option<&str>) -> Option<f64> {
    match unit?.trim().to_ascii_lowercase().as_str() {
        "m" | "meter" | "metre" | "meters" | "metres" | "公尺" | "米" => Some(1.0),
        "mm" | "毫米" | "公釐" => Some(0.001),
        "cm" | "公分" => Some(0.01),
        "km" | "公里" => Some(1000.0),
        "ft" | "foot" | "feet" | "'" => Some(0.3048),
        "in" | "inch" | "inches" | "\"" => Some(0.0254),
        _ => None,
    }
}

pub(super) fn axes(rotation: Option<f64>, orientation: &[f64]) -> Option<[Point; 2]> {
    if let Some(angle) = rotation {
        let (s, c) = angle.sin_cos();
        return Some([[c, s, 0.0], [-s, c, 0.0]]);
    }
    // V8 stores the world-to-local quaternion (w,x,y,z). Use the transpose
    // to bring local XY axes, including tilted arcs, back into model space.
    let &[w, x, y, z] = orientation else {
        return None;
    };
    let norm2 = w * w + x * x + y * y + z * z;
    if !norm2.is_finite() || norm2 < 1e-20 {
        return None;
    }
    let k = 2.0 / norm2;
    Some([
        [
            1.0 - k * (y * y + z * z),
            k * (x * y - w * z),
            k * (x * z + w * y),
        ],
        [
            k * (x * y + w * z),
            1.0 - k * (x * x + z * z),
            k * (y * z - w * x),
        ],
    ])
}

fn draw(feature: &mut Feature, data: &Data) {
    let line = |a: &V8Point, b: &V8Point| [a.master.as_array(), b.master.as_array()];
    match data {
        Data::Line { start, end } => feature.segments.push(line(start, end)),
        Data::LineString { vertices } | Data::Shape { vertices } if vertices.len() >= 2 => {
            feature
                .segments
                .extend(vertices.windows(2).map(|v| line(&v[0], &v[1])));
            if matches!(data, Data::Shape { .. }) {
                let last = &vertices[vertices.len() - 1];
                if last.master != vertices[0].master {
                    feature.segments.push(line(last, &vertices[0]));
                }
            }
        }
        Data::Ellipse {
            center,
            primary_axis_master: a,
            secondary_axis_master: b,
            rotation_radians,
            orientation,
            ..
        }
        | Data::Arc {
            center,
            primary_axis_master: a,
            secondary_axis_master: b,
            rotation_radians,
            orientation,
            ..
        } => {
            let Some([u, v]) = axes(*rotation_radians, orientation) else {
                return;
            };
            let (start, sweep) = match data {
                Data::Arc {
                    start_angle_radians,
                    sweep_angle_radians,
                    ..
                } => (*start_angle_radians, *sweep_angle_radians),
                _ => (0.0, TAU),
            };
            if sweep == 0.0 || *a <= 0.0 || *b <= 0.0 {
                return;
            }
            let count = (sweep.abs() / TAU * 96.0).ceil().clamp(2.0, 384.0) as usize;
            let p = center.master.as_array();
            let point = |i: usize| {
                let (sin, cos) = (start + sweep * (i as f64 / count as f64)).sin_cos();
                std::array::from_fn(|j| p[j] + a * cos * u[j] + b * sin * v[j])
            };
            feature
                .segments
                .extend((0..count).map(|i| [point(i), point(i + 1)]));
        }
        Data::Mesh { points, faces, .. } => {
            // Do not fan-triangulate arbitrary concave or non-planar loops.
            for face in faces {
                let ids = &face.point_indices;
                if ids.len() < 3 || ids.iter().any(|&i| i >= points.len()) {
                    continue;
                }
                if let &[a, b, c] = ids.as_slice() {
                    feature
                        .triangles
                        .push([a, b, c].map(|i| points[i].master.as_array()));
                } else {
                    for (i, &id) in ids.iter().enumerate() {
                        if face.visible_edges.get(i).copied().unwrap_or(true) {
                            feature
                                .segments
                                .push(line(&points[id], &points[ids[(i + 1) % ids.len()]]));
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

fn hidden(element: &V8Element, elements: &[V8Element]) -> bool {
    std::iter::successors(Some(element), |e| {
        e.parent_index.and_then(|i| elements.get(i))
    })
    .take(elements.len())
    .any(|e| e.common.properties & 0x80 != 0)
}

pub(super) fn read(input: &Path, vertex_limit: usize) -> Result<Scene> {
    let (doc, corrections) =
        super::dgn_hierarchy::read(&fs::read(input)?).context("DGN V8 model decoding failed")?;
    let levels = levels(&doc);
    let library = super::dgn_shared::Library::new(&doc);
    let mut features = Vec::new();
    let mut models = Vec::new();
    let mut unrendered = BTreeMap::<String, usize>::new();
    let mut scale = None;
    let mut vertices = 0;
    for (model, corrected) in doc.models.iter().zip(corrections) {
        let md = &model.metadata;
        let model_scale = unit_scale(md.master_unit.as_deref());
        if !model.elements.is_empty() {
            let s = model_scale.with_context(|| {
                format!("Unknown DGN unit {:?} in model {}", md.master_unit, md.name)
            })?;
            ensure!(
                scale.is_none_or(|other| other == s),
                "Mixed DGN model units cannot share a preview"
            );
            scale = Some(s);
        }
        // Empty reference-only models can contain an inverted sentinel box.
        // Do not publish its extreme values as usable engineering coordinates.
        let low = md.extents_master.low.as_array();
        let high = md.extents_master.high.as_array();
        let range = (0..3).all(|i| low[i] <= high[i]).then_some([low, high]);
        models.push(json!({
            "index":md.index, "name":md.name, "dimension":md.dimension.value(),
            "master_unit":md.master_unit, "sub_unit":md.sub_unit, "uor_per_master":md.uor_per_master,
            "global_origin_uor":md.global_origin_uor.as_array(), "element_count":model.elements.len(),
            "range_master":range, "corrected_parent_count":corrected
        }));
        let mut grouped = vec![false; model.elements.len()];
        for element in &model.elements {
            if grouped[element.index] {
                for &i in &element.child_indices {
                    grouped[i] = true;
                }
                continue;
            }
            let h = &element.common;
            let level = levels.get(&h.level);
            let (color_rgb, source) = preview_color(h.color_index, level);
            let is_hidden = hidden(element, &model.elements);
            let mut feature = Feature {
                handle: format!("{}:{}:{}", md.index, h.element_id, element.index),
                kind: element.kind().into(),
                layer: level
                    .map(|l| l.name.clone())
                    .unwrap_or_else(|| format!("Level {}", h.level)),
                color_rgb,
                color_source: source.into(),
                details: json!({
                    "model_index":md.index, "element_id":h.element_id.to_string(),
                    "element_type":element.raw.element_type, "parent_index":element.parent_index,
                    "level_id":h.level, "color_index":h.color_index, "level_color_index":level.map(|l|l.color),
                    "hidden":is_hidden
                }),
                ..Default::default()
            };
            if !is_hidden {
                let meters = scale.unwrap_or(1.);
                let mut consumed = false;
                if matches!(element.raw.element_type, 2 | 19 | 23)
                    && super::dgn_solid::draw(model, element, meters, &mut feature).is_some()
                {
                    consumed = true;
                    if matches!(element.data, Data::Cell { .. }) {
                        // Smart Solid headers use the container level. The
                        // display components carry the actual layer and color.
                        let mut graphics = element
                            .child_indices
                            .iter()
                            .map(|&i| &model.elements[i])
                            .filter(|c| matches!(c.raw.element_type, 3 | 4 | 6 | 15 | 16 | 27));
                        if let Some(first) = graphics.next() {
                            let c = &first.common;
                            if graphics.all(|g| {
                                g.common.level == c.level && g.common.color_index == c.color_index
                            }) {
                                let lv = levels.get(&c.level);
                                feature.layer = lv
                                    .map(|l| l.name.clone())
                                    .unwrap_or_else(|| format!("Level {}", c.level));
                                let (rgb, source) = preview_color(c.color_index, lv);
                                feature.color_rgb = rgb;
                                feature.color_source = source.into();
                                feature.details["display_level_id"] = c.level.into();
                                feature.details["display_color_index"] = c.color_index.into();
                                feature.details["display_level_color_index"] =
                                    json!(lv.map(|l| l.color));
                            }
                        }
                    }
                } else if let Data::SharedCellInstance { .. } = &element.data {
                    if let Some(color) =
                        library.draw(element, md.uor_per_master, meters, &mut feature)
                    {
                        let (rgb, source) = preview_color(color, level);
                        feature.color_rgb = rgb;
                        feature.color_source = source.replace("element", "definition");
                        feature.details["definition_color_index"] = color.into();
                        if !feature.triangles.is_empty() {
                            feature.kind = "3DSOLID".into();
                        }
                    }
                } else if let Data::BSplineCurve { .. } = &element.data {
                    let records = std::iter::once(&element.raw)
                        .chain(
                            element
                                .child_indices
                                .iter()
                                .map(|&i| &model.elements[i].raw),
                        )
                        .collect::<Vec<_>>();
                    if let Some(path) = super::dgn_shared::spline(&records) {
                        let p = |[x, y, z]: Point| {
                            md.to_master(ezdgn_core::V8Point3::new(x, y, z)).as_array()
                        };
                        feature
                            .segments
                            .extend(path.windows(2).map(|w| [p(w[0]), p(w[1])]));
                        consumed = true;
                    }
                } else if !element.child_indices.is_empty()
                    && element
                        .child_indices
                        .iter()
                        .all(|&i| matches!(model.elements[i].raw.element_type, 2 | 35))
                    && matches!(element.data, Data::Cell { .. })
                {
                    // An assembly only groups instances. Each child still has
                    // a separate selectable range and its own placement.
                    continue;
                } else if let Data::ComplexChain { .. } = &element.data {
                    if element.child_indices.iter().all(|&i| {
                        let e = &model.elements[i];
                        matches!(e.raw.element_type, 3 | 4 | 16)
                            && e.common.level == h.level
                            && e.common.color_index == h.color_index
                            && !hidden(e, &model.elements)
                    }) {
                        for &i in &element.child_indices {
                            draw(&mut feature, &model.elements[i].data);
                        }
                        consumed = !feature.segments.is_empty();
                    }
                } else {
                    draw(&mut feature, &element.data);
                }
                if consumed && !element.child_indices.is_empty() {
                    for &i in &element.child_indices {
                        grouped[i] = true;
                    }
                    feature.details["components"] = json!(element.child_indices);
                }
            }
            if feature.segments.is_empty() && feature.triangles.is_empty() {
                *unrendered.entry(feature.kind.clone()).or_default() += 1;
            }
            vertices += 2 * feature.segments.len() + 3 * feature.triangles.len();
            ensure!(
                vertices <= vertex_limit,
                "DGN geometry exceeds {vertex_limit} vertices"
            );
            features.push(feature);
        }
    }
    Ok(Scene {
        units_to_meters: scale.unwrap_or(1.0),
        metadata: json!({
            "format":"DGN V8", "reader":"ezdgn-core", "reader_version":ezdgn_core::VERSION,
            "models":models, "skipped_models":doc.raw.skipped_models,
            "unrendered_by_kind":unrendered,
            "source_record_count":doc.models.iter().map(|m|m.elements.len()).sum::<usize>(),
            "color_policy":"Approximate RGB by element, shared definition or level index. Active file palette is unresolved.",
            "geometry_policy":"Count logical graphics after grouping consumed records. Supported solids replace their display edges. Unsupported bodies may retain boundary graphics. External references are not expanded."
        }),
        features,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tilted_arc_uses_inverse_orientation_and_signed_sweep() {
        let q = 0.5_f64.sqrt();
        let p = ezdgn_core::V8Point3::new(20.0, 30.0, 40.0);
        let mut f = Feature::default();
        draw(
            &mut f,
            &Data::Arc {
                start_angle_radians: 0.0,
                sweep_angle_radians: -TAU / 4.0,
                primary_axis_uor: 2000.0,
                secondary_axis_uor: 1000.0,
                primary_axis_master: 2.0,
                secondary_axis_master: 1.0,
                rotation_radians: None,
                orientation: vec![q, -q, 0.0, 0.0],
                center: V8Point { uor: p, master: p },
            },
        );
        assert_eq!(f.segments[0][0], [22.0, 30.0, 40.0]);
        assert_eq!(f.segments.last().unwrap()[1], [20.0, 30.0, 39.0]);
        assert!(axes(None, &[0.0; 4]).is_none());
    }

    #[test]
    fn mesh_preserves_triangle_and_only_visible_polygon_edges() {
        use ezdgn_core::{V8MeshFace, V8Point3};
        let points = [(0., 0.), (2., 0.), (2., 1.), (0., 1.)]
            .into_iter()
            .map(|(x, y)| {
                let master = V8Point3::new(x, y, 2.);
                V8Point {
                    uor: master,
                    master,
                }
            })
            .collect();
        let mut f = Feature::default();
        draw(
            &mut f,
            &Data::Mesh {
                child_count: 4,
                style: 1,
                points,
                faces: vec![
                    V8MeshFace {
                        point_indices: vec![0, 1, 2],
                        visible_edges: vec![true; 3],
                    },
                    V8MeshFace {
                        point_indices: vec![0, 1, 2, 3],
                        visible_edges: vec![true, false, false, true],
                    },
                    V8MeshFace {
                        point_indices: vec![0, 1, 4],
                        visible_edges: vec![true; 3],
                    },
                ],
            },
        );
        assert_eq!(f.triangles.len(), 1);
        assert_eq!(f.segments.len(), 2);
        assert_eq!(f.segments[1], [[0., 1., 2.], [0., 0., 2.]]);
    }

    #[test]
    fn level_color_is_explicitly_a_fallback() {
        let level = Level {
            name: "L".into(),
            color: 6,
        };
        assert_eq!(
            preview_color(u32::MAX, Some(&level)),
            ([255, 127, 0], "fallback_dgn_level_index")
        );
        assert_eq!(preview_color(3, Some(&level)).0, [255, 0, 0]);
        assert_eq!(
            preview_color(u32::MAX, None).1,
            "fallback_unresolved_dgn_color"
        );
        assert_eq!(unit_scale(Some("mm")), Some(0.001));
        assert!(unit_scale(None).is_none());
    }
}
