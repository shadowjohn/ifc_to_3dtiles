//! Standalone local CAD preview. Keep CAD units and double precision until GLB packing.
mod dgn;
mod dgn_hierarchy;
mod dgn_parasolid;
mod dgn_shared;
mod dgn_solid;
mod dwg;
mod solid;
mod spline_surface;
mod surface;
mod tiles;

pub use tiles::write_tiles;

use std::{fs, io::Write, path::Path};

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

use crate::{
    geometry::{Bounds, Vec3},
    glb::pack_glb,
};

type Point = [f64; 3];
const MAX_VERTICES: usize = 12_000_000;

fn local_position(p: Point, origin: Point, scale: f64) -> [f32; 3] {
    std::array::from_fn(|k| ((p[k] - origin[k]) * scale) as f32)
}

#[derive(Default)]
struct Feature {
    handle: String,
    kind: String,
    layer: String,
    color_rgb: [u8; 3],
    color_source: String,
    segments: Vec<[Point; 2]>,
    triangles: Vec<[Point; 3]>,
    // In model space, one normal per corner. Empty for flat-shaded input.
    normals: Vec<[[f32; 3]; 3]>,
    details: Value,
}

struct Scene {
    metadata: Value,
    features: Vec<Feature>,
    units_to_meters: f64,
}

fn read_scene(input: &Path, output: &Path, limit: usize) -> Result<(String, Scene)> {
    let ext = input
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    ensure!(
        matches!(ext.as_str(), "dwg" | "dgn"),
        "Expected a .dwg or .dgn file"
    );
    let info = fs::metadata(input).with_context(|| format!("Cannot read {}", input.display()))?;
    ensure!(
        info.is_file() && (8..=256 * 1024 * 1024).contains(&info.len()),
        "Expected a CAD file between 8 bytes and 256 MiB"
    );
    ensure!(
        !output.exists() || fs::read_dir(output)?.next().is_none(),
        "Choose a new or empty output directory"
    );
    let scene = match ext.as_str() {
        "dwg" => dwg::read(input, limit),
        _ => dgn::read(input, limit),
    }
    .with_context(|| format!("Cannot decode {}", input.display()))?;
    Ok((ext, scene))
}

pub fn write_preview(input: &Path, output: &Path) -> Result<()> {
    let (ext, scene) = read_scene(input, output, MAX_VERTICES)?;
    let (report, glb) = encode(scene, input)?;
    fs::create_dir_all(output)?;
    let mut writer = std::io::BufWriter::new(fs::File::create_new(
        output.join(format!("{ext}_report.json")),
    )?);
    serde_json::to_writer(&mut writer, &report)?;
    writer.flush()?;
    if glb.is_empty() {
        bail!(
            "No supported visible geometry in {}. See {ext}_report.json",
            input.display()
        );
    }
    fs::File::create_new(output.join("linework.glb"))?.write_all(&glb)?;
    Ok(())
}

fn encode(scene: Scene, input: &Path) -> Result<(Value, Vec<u8>)> {
    let Scene {
        metadata,
        mut features,
        units_to_meters: scale,
    } = scene;
    ensure!(scale.is_finite() && scale > 0.0, "Invalid CAD units");
    let mut bounds = Bounds::empty();
    let mut partial = 0usize;
    let (mut segments, mut triangles, mut rendered, mut hidden) = (0usize, 0usize, 0usize, 0usize);
    let mut entities = Vec::with_capacity(features.len());
    for f in &features {
        ensure!(
            f.normals.is_empty() || f.normals.len() == f.triangles.len(),
            "Triangle/normal count mismatch in {}",
            f.handle
        );
        for &[x, y, z] in f
            .segments
            .iter()
            .flatten()
            .chain(f.triangles.iter().flatten())
        {
            ensure!(
                x.is_finite() && y.is_finite() && z.is_finite(),
                "Invalid CAD coordinate in {}",
                f.handle
            );
            bounds.include(Vec3::new(x, y, z));
        }
    }
    let origin = if bounds.is_valid() {
        bounds.center().to_array()
    } else {
        [0.; 3]
    };
    for f in &mut features {
        // Adjacent trim samples may collapse to one GLB position. Compact both
        // streams before assigning entity ranges so picking stays in sync.
        if !f.normals.is_empty() {
            let mut keep = 0;
            for i in 0..f.triangles.len() {
                let [a, b, c] = f.triangles[i].map(|p| local_position(p, origin, scale));
                if a == b || b == c || c == a {
                    continue;
                }
                if keep != i {
                    f.triangles[keep] = f.triangles[i];
                    f.normals[keep] = f.normals[i];
                }
                keep += 1;
            }
            if keep < f.triangles.len() {
                f.details["collapsed_triangles"] = json!(f.triangles.len() - keep);
                f.triangles.truncate(keep);
                f.normals.truncate(keep);
            }
        }
        if !(f.segments.is_empty() && f.triangles.is_empty()) {
            rendered += 1;
            partial += usize::from(f.details["partial"] == true);
        } else if f.details["hidden"] == true {
            hidden += 1;
        }
        entities.push(json!({
            "handle":f.handle, "kind":f.kind, "layer":f.layer,
            "color_rgb":f.color_rgb, "color_source":f.color_source,
            "segment_start":segments,"segment_count":f.segments.len(),
            "triangle_start":triangles,"triangle_count":f.triangles.len(),
            "details": f.details.take()
        }));
        segments += f.segments.len();
        triangles += f.triangles.len();
    }
    let unsupported = features.len() - rendered - hidden;
    let mut report = json!({
        "file": input.file_name().unwrap_or_default().to_string_lossy(),
        "metadata":metadata,"units_to_meters":scale,"origin_wcs":origin,
        "entity_count":features.len(),"rendered_count":rendered,
        "unsupported_count":unsupported,"hidden_count":hidden,"partial_count":partial,
        "segment_count":segments,"triangle_count":triangles
    });
    report["entities"] = Value::Array(entities);
    if rendered == 0 {
        return Ok((report, Vec::new()));
    }
    let vertex_count = segments * 2 + triangles * 3;
    ensure!(
        vertex_count <= MAX_VERTICES,
        "CAD preview exceeds 12 million vertices"
    );
    // Lines keep their original 24 bytes per vertex. Only surfaces add normals.
    let mut bin = Vec::with_capacity(vertex_count * 24 + triangles * 36);
    let mut views = Vec::new();
    let mut accessors = Vec::new();
    let mut primitives = Vec::new();
    let mut materials = Vec::new();
    // Separate position/color streams preserve a simple range per source entity.
    for (mode, count) in [(1, segments * 2), (4, triangles * 3)] {
        if count == 0 {
            continue;
        }
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        let first = views.len();
        views.push(json!({"buffer":0,"byteOffset":bin.len(),"byteLength":count*12,"target":34962}));
        for feature in &features {
            let points: &[Point] = if mode == 1 {
                feature.segments.as_flattened()
            } else {
                feature.triangles.as_flattened()
            };
            for p in points {
                for (i, v) in local_position(*p, origin, scale).into_iter().enumerate() {
                    ensure!(v.is_finite(), "CAD coordinates exceed f32 range");
                    min[i] = min[i].min(v);
                    max[i] = max[i].max(v);
                    bin.extend_from_slice(&v.to_le_bytes());
                }
            }
        }
        accessors.push(json!({"bufferView":first,"componentType":5126,"count":count,"type":"VEC3","min":min,"max":max}));
        views.push(json!({"buffer":0,"byteOffset":bin.len(),"byteLength":count*12,"target":34962}));
        for feature in &features {
            let n = if mode == 1 {
                feature.segments.len() * 2
            } else {
                feature.triangles.len() * 3
            };
            let color = feature.color_rgb.map(|c| linear(c).to_le_bytes());
            for _ in 0..n {
                bin.extend_from_slice(color.as_flattened());
            }
        }
        accessors
            .push(json!({"bufferView":first+1,"componentType":5126,"count":count,"type":"VEC3"}));
        let mut attributes = json!({"POSITION":first,"COLOR_0":first+1});
        let material = materials.len();
        if mode == 4 {
            views.push(
                json!({"buffer":0,"byteOffset":bin.len(),"byteLength":count*12,"target":34962}),
            );
            for feature in &features {
                for (i, &triangle) in feature.triangles.iter().enumerate() {
                    let local = triangle.map(|p| local_position(p, origin, scale));
                    for normal in triangle_normals(local, feature.normals.get(i)) {
                        bin.extend_from_slice(normal.map(f32::to_le_bytes).as_flattened());
                    }
                }
            }
            accessors.push(
                json!({"bufferView":first+2,"componentType":5126,"count":count,"type":"VEC3"}),
            );
            attributes["NORMAL"] = json!(first + 2);
            materials.push(json!({"doubleSided":true,"pbrMetallicRoughness":{
                "metallicFactor":0,"roughnessFactor":0.8
            }}));
        } else {
            materials.push(json!({"doubleSided":true,"extensions":{"KHR_materials_unlit":{}}}));
        }
        primitives.push(json!({"attributes":attributes,"material":material,"mode":mode}));
    }
    let mut doc = json!({
        "asset":{"version":"2.0","generator":"ifc_to_3dtiles cad-preview"},
        "scene":0,"scenes":[{"nodes":[0]}],
        "nodes":[{"mesh":0,"matrix":[1,0,0,0,0,0,-1,0,0,1,0,0,0,0,0,1],
                 "extras":{"origin_wcs":origin,"units_to_meters":scale}}],
        "meshes":[{"primitives":primitives}],
        "extensionsUsed":["KHR_materials_unlit"],
        "materials":materials,
        "buffers":[{"byteLength":bin.len()}],"bufferViews":views,"accessors":accessors
    });
    if segments == 0 {
        doc.as_object_mut().unwrap().remove("extensionsUsed");
    }
    drop(features);
    Ok((report, pack_glb(doc, bin)?))
}

fn triangle_normals(triangle: [[f32; 3]; 3], supplied: Option<&[[f32; 3]; 3]>) -> [[f32; 3]; 3] {
    fn unit(v: Vec3) -> Option<[f32; 3]> {
        let len = v.length();
        (len.is_finite() && len > 0.0).then(|| (v / len).to_array().map(|n| n as f32))
    }

    // A very thin triangle can change orientation at GLB precision. Check the
    // normal against the actual stored positions, doing the math in f64.
    let [a, b, c] = triangle.map(|[x, y, z]| Vec3::new(x.into(), y.into(), z.into()));
    let cross = (b - a).cross(c - a);
    let Some(flat) = unit(cross) else {
        return [[0.0, 0.0, 1.0]; 3];
    };
    match supplied {
        Some(normals) => normals.map(|[x, y, z]| {
            let n = Vec3::new(x.into(), y.into(), z.into());
            unit(n).filter(|_| n.dot(cross) >= 0.).unwrap_or(flat)
        }),
        None => [flat; 3],
    }
}

// glTF vertex colors are linear RGB, while CAD palettes store sRGB.
fn linear(c: u8) -> f32 {
    let v = c as f32 / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preview(features: Vec<Feature>) -> Result<Vec<u8>> {
        let scene = Scene {
            features,
            metadata: Value::Null,
            units_to_meters: 1.0,
        };
        encode(scene, Path::new("test.dwg")).map(|(_, bytes)| bytes)
    }

    fn unpack(bytes: &[u8]) -> (Value, &[u8]) {
        let len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        (
            serde_json::from_slice(&bytes[20..20 + len]).unwrap(),
            &bytes[28 + len..],
        )
    }

    fn line() -> Feature {
        Feature {
            segments: vec![[[-1., 0., 0.], [1., 0., 0.]]],
            color_rgb: [255, 0, 0],
            ..Default::default()
        }
    }

    #[test]
    fn line_only_glb_matches_original_layout_and_bytes() {
        let glb = preview(vec![line()]).unwrap();
        let doc = json!({
            "asset":{"version":"2.0","generator":"ifc_to_3dtiles cad-preview"},
            "scene":0,"scenes":[{"nodes":[0]}],
            "nodes":[{"mesh":0,"matrix":[1,0,0,0,0,0,-1,0,0,1,0,0,0,0,0,1],
                "extras":{"origin_wcs":[0.0,0.0,0.0],"units_to_meters":1.0}}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0,"COLOR_0":1},"material":0,"mode":1}]}],
            "extensionsUsed":["KHR_materials_unlit"],
            "materials":[{"doubleSided":true,"extensions":{"KHR_materials_unlit":{}}}],
            "buffers":[{"byteLength":48}],
            "bufferViews":[
                {"buffer":0,"byteOffset":0,"byteLength":24,"target":34962},
                {"buffer":0,"byteOffset":24,"byteLength":24,"target":34962}
            ],
            "accessors":[
                {"bufferView":0,"componentType":5126,"count":2,"type":"VEC3",
                 "min":[-1.0,0.0,0.0],"max":[1.0,0.0,0.0]},
                {"bufferView":1,"componentType":5126,"count":2,"type":"VEC3"}
            ]
        });
        let bin = [-1., 0., 0., 1., 0., 0., 1., 0., 0., 1., 0., 0.].map(f32::to_le_bytes);
        assert_eq!(glb, pack_glb(doc, bin.as_flattened().to_vec()).unwrap());
    }

    #[test]
    fn mixed_glb_has_separate_lit_surface_and_normal_stream() {
        let corners = [[0., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
        let surface = Feature {
            triangles: vec![corners],
            normals: vec![[[0., 2., 0.], [0., 0., 0.], [f32::NAN, 0., 0.]]],
            ..Default::default()
        };
        let glb = preview(vec![line(), surface]).unwrap();
        let (doc, bin) = unpack(&glb);
        let primitives = &doc["meshes"][0]["primitives"];
        assert_eq!(primitives[0]["material"], 0);
        assert!(primitives[0]["attributes"].get("NORMAL").is_none());
        assert_eq!(primitives[1]["material"], 1);
        assert_eq!(primitives[1]["attributes"]["NORMAL"], 4);
        assert_eq!(
            doc["materials"][1],
            json!({"doubleSided":true,
            "pbrMetallicRoughness":{"metallicFactor":0,"roughnessFactor":0.8}})
        );
        assert_eq!(
            doc["accessors"][4],
            json!({"bufferView":4,"componentType":5126,"count":3,"type":"VEC3"})
        );
        assert_eq!(doc["bufferViews"][4]["byteOffset"], 120);
        let expected = [0., 1., 0., 1., 0., 0., 1., 0., 0.].map(f32::to_le_bytes);
        assert_eq!(&bin[120..], expected.as_flattened());
    }

    #[test]
    fn glb_precision_collapse_preserves_ranges_and_normal_orientation() {
        let p = [100., 0., 0.];
        let f = Feature {
            triangles: vec![
                [p, [100.00000001, 0., 0.], [100., 1., 0.]],
                [p, [100., 1., 0.], [100., 0., 1.]],
            ],
            normals: vec![[[0., 1., 0.]; 3], [[-1., 0., 0.]; 3]],
            ..Default::default()
        };
        let scene = Scene {
            metadata: Value::Null,
            features: vec![line(), f],
            units_to_meters: 1.,
        };
        let (report, glb) = encode(scene, Path::new("test.dwg")).unwrap();
        assert_eq!(report["triangle_count"], 1);
        assert_eq!(report["entities"][1]["details"]["collapsed_triangles"], 1);
        let (_, bin) = unpack(&glb);
        let expected = [1., 0., 0.].map(f32::to_le_bytes);
        assert_eq!(&bin[120..], expected.as_flattened().repeat(3));
    }

    #[test]
    fn surface_only_glb_uses_flat_and_safe_normals() {
        let a = [291000., 2784000., 0.];
        let triangles = vec![
            [a, [291000., 2784000.001, 0.], [291000., 2784000., 1.]],
            [a; 3],
        ];
        let mismatched = Feature {
            triangles: triangles.clone(),
            normals: vec![[[0.; 3]; 3]],
            ..Default::default()
        };
        assert!(preview(vec![mismatched]).is_err());
        let surface = Feature {
            triangles,
            ..Default::default()
        };
        let glb = preview(vec![surface]).unwrap();
        let (doc, bin) = unpack(&glb);
        assert!(doc.get("extensionsUsed").is_none());
        assert_eq!(doc["meshes"][0]["primitives"][0]["material"], 0);
        assert_eq!(doc["meshes"][0]["primitives"][0]["attributes"]["NORMAL"], 2);
        let flat = [1., 0., 0.].map(f32::to_le_bytes);
        let safe = [0., 0., 1.].map(f32::to_le_bytes);
        assert_eq!(&bin[144..180], flat.as_flattened().repeat(3));
        assert_eq!(&bin[180..], safe.as_flattened().repeat(3));
    }
}
