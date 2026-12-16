use acadrust::{
    Arc, CadDocument, Color, DwgWriter, DxfVersion, EntityType, Line, LwPolyline, Vector2, Vector3,
};
use anyhow::Result;
use ifc_to_3dtiles::cad_preview::{write_preview, write_tiles};
use serde_json::Value;
use std::{f64::consts::PI, fs};
use tempfile::tempdir;

#[test]
fn dwg_colors_ocs_bulges_and_large_world_coordinates_survive_glb() -> Result<()> {
    let work = tempdir()?;
    let input = work.path().join("圖面 A.DWG");
    let output = work.path().join("preview");
    let mut doc = CadDocument::with_version(DxfVersion::AC1027);
    doc.header.insertion_units = 6;
    doc.layers.get_mut("0").unwrap().color = Color::Index(32);
    let line = Line::from_coords(291990., 2784760., 0., 291990.001, 2784760., 0.);
    doc.add_entity(EntityType::Line(line))?;
    let mut poly = LwPolyline::new();
    poly.common.color = Color::from_rgb(18, 76, 200);
    poly.normal = Vector3::UNIT_Y;
    poly.elevation = 2784760.;
    poly.add_point_with_bulge(Vector2::new(-291990., 0.), -1.);
    poly.add_point(Vector2::new(-291988., 0.));
    doc.add_entity(EntityType::LwPolyline(poly))?;
    let mut arc = Arc::from_coords(-291990., 0., 2784760., 2., 1.5 * PI, 0.);
    arc.normal = Vector3::UNIT_Y;
    doc.add_entity(EntityType::Arc(arc))?;
    let mut hidden = Line::from_coords(0., 0., 0., 1., 1., 1.);
    hidden.common.invisible = true;
    doc.add_entity(EntityType::Line(hidden))?;
    DwgWriter::write_to_file(&input, &doc)?;
    let source = fs::read(&input)?;
    fs::create_dir(&output)?;
    write_preview(&input, &output)?;
    let report: Value = serde_json::from_slice(&fs::read(output.join("dwg_report.json"))?)?;
    assert_eq!(report["hidden_count"], 1);
    assert_eq!(report["rendered_count"], 3);
    assert_eq!(report["unsupported_count"], 0);
    let entities = report["entities"].as_array().unwrap();
    let find = |kind: &str| {
        entities
            .iter()
            .find(|e| e["kind"] == kind && e["segment_count"] != 0)
            .unwrap()
    };
    let line = find("LINE");
    let poly = find("LWPOLYLINE");
    let arc = find("ARC");
    assert_eq!(line["color_source"], "layer");
    assert_eq!(line["color_rgb"], serde_json::json!([204, 102, 0]));
    assert_eq!(poly["color_source"], "entity");
    assert_eq!(poly["color_rgb"], serde_json::json!([18, 76, 200]));
    assert!(arc["segment_count"].as_u64().unwrap() >= 18);
    let glb = fs::read(output.join("linework.glb"))?;
    let u32_at = |i: usize| u32::from_le_bytes(glb[i..i + 4].try_into().unwrap()) as usize;
    assert_eq!(&glb[..4], b"glTF");
    assert_eq!(glb.len(), u32_at(8));
    let end = 20 + u32_at(12);
    let gltf: Value = serde_json::from_slice(&glb[20..end])?;
    let bytes = &glb[end + 8..];
    let read = |i: usize| f32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as f64;
    let at = |e: &Value| e["segment_start"].as_u64().unwrap() as usize * 24;
    let wcs = |pos: usize, axis: usize| {
        read(pos + axis * 4) + report["origin_wcs"][axis].as_f64().unwrap()
    };
    let colors = gltf["bufferViews"][1]["byteOffset"].as_u64().unwrap() as usize;
    assert_eq!(gltf["meshes"][0]["primitives"][0]["mode"], 1);
    assert_eq!(
        gltf["meshes"][0]["primitives"][0]["attributes"]["COLOR_0"],
        1
    );
    assert!((read(colors + at(line)) - 0.60382734).abs() < 1e-6);
    assert!((wcs(at(line) + 12, 0) - 291990.001).abs() < 1e-6);
    let middle = at(poly) + poly["segment_count"].as_u64().unwrap() as usize / 2 * 24;
    assert!((wcs(middle, 1) - 2784760.).abs() < 1e-6);
    assert!(wcs(middle, 2) > 0.99);
    assert!((wcs(at(arc), 2) + 2.).abs() < 1e-6);
    assert!(write_preview(&input, &output).is_err());
    assert_eq!(fs::read(&input)?, source);
    assert_eq!(fs::read(output.join("linework.glb"))?, glb);
    Ok(())
}

#[test]
fn broken_cad_does_not_leave_a_model() -> Result<()> {
    let work = tempdir()?;
    for ext in ["dwg", "dgn", "txt"] {
        let input = work.path().join(format!("broken.{ext}"));
        let output = work.path().join("out");
        fs::write(&input, b"not a CAD drawing")?;
        assert!(write_preview(&input, &output).is_err());
        assert!(!output.join("linework.glb").exists());
    }
    Ok(())
}

#[test]
fn cad_tiles_preserve_local_units_transforms_and_hidden_entities() -> Result<()> {
    let work = tempdir()?;
    let input = work.path().join("分磚.dwg");
    let output = work.path().join("tileset");
    let mut doc = CadDocument::with_version(DxfVersion::AC1027);
    doc.header.insertion_units = 4; // millimetres
    let x0 = 291990000.;
    let y0 = 2784760000.;
    for i in 0..32 {
        let x = x0 + i as f64 * 1000.;
        doc.add_entity(EntityType::Line(Line::from_coords(
            x,
            y0,
            0.,
            x + 100.,
            y0,
            0.,
        )))?;
    }
    let mut hidden = Line::from_coords(-3., 0., 0., -2., 0., 0.);
    hidden.common.invisible = true;
    doc.add_entity(EntityType::Line(hidden))?;
    DwgWriter::write_to_file(&input, &doc)?;
    assert!(write_tiles(&input, &output, 0).is_err());
    assert!(!output.exists());
    write_tiles(&input, &output, 1024)?;
    assert!(write_tiles(&input, &output, 1024).is_err());
    let read = |name: &str| -> Result<Value> {
        Ok(serde_json::from_slice(&fs::read(output.join(name))?)?)
    };
    let root = read("tileset.json")?;
    let report = read("cad_report.json")?;
    assert_eq!(root["asset"]["version"], "1.1");
    assert_eq!(root["extras"]["georeferenced"], false);
    assert_eq!(report["entity_count"], 33);
    assert_eq!(report["hidden_count"], 1);
    assert_eq!(report["unrendered"].as_array().unwrap().len(), 1);
    assert_eq!(report["segment_count"], 32);
    assert_eq!(report["tile_count"], 2);
    assert_eq!(report["units_to_meters"], 0.001);
    let origin = report["origin_wcs"][0].as_f64().unwrap();
    assert_eq!(origin, x0 + 15550.);
    let mut starts = Vec::new();
    for child in root["root"]["children"].as_array().unwrap() {
        let sub = read(child["extras"]["report"].as_str().unwrap())?;
        let offset = child["transform"][12].as_f64().unwrap();
        assert_eq!(
            offset,
            (sub["origin_wcs"][0].as_f64().unwrap() - origin) * 0.001
        );
        let half = child["boundingVolume"]["box"][3].as_f64().unwrap();
        assert!(offset.abs() + half <= root["root"]["boundingVolume"]["box"][3].as_f64().unwrap());
        let data = fs::read(output.join(child["content"]["uri"].as_str().unwrap()))?;
        let len = u32::from_le_bytes(data[12..16].try_into().unwrap()) as usize;
        for line in data[28 + len..].chunks_exact(24).take(16) {
            let x = f32::from_le_bytes(line[..4].try_into().unwrap()) as f64;
            assert!(x.abs() <= half);
            let wcs = origin + (x + offset) * 1000.;
            assert!((wcs - wcs.round()).abs() < 0.001);
            starts.push((wcs - x0).round() as i32);
        }
    }
    starts.sort();
    assert_eq!(starts, (0..32).map(|i| i * 1000).collect::<Vec<_>>());
    Ok(())
}

#[test]
fn cad_tiles_do_not_publish_an_empty_scene() -> Result<()> {
    let work = tempdir()?;
    let input = work.path().join("empty.dwg");
    let output = work.path().join("tileset");
    let mut doc = CadDocument::with_version(DxfVersion::AC1027);
    let mut hidden = Line::from_coords(1., 0., 0., 3., 0., 0.);
    hidden.common.invisible = true;
    doc.add_entity(EntityType::Line(hidden))?;
    DwgWriter::write_to_file(&input, &doc)?;
    assert!(write_tiles(&input, &output, 1024).is_err());
    assert!(output.join("cad_report.json").is_file());
    assert!(!output.join("tileset.json").exists());
    Ok(())
}
