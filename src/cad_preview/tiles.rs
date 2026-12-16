//! Explicit CAD tiles in local metres. No CRS is inferred from the drawing.
use super::{Bounds, Feature, MAX_VERTICES, Point, Scene, Value, Vec3, encode, json, read_scene};
use anyhow::{Result, ensure};
use std::{fs, io::Write, path::Path};

struct Item {
    feature: Feature,
    bounds: Bounds,
    bytes: usize,
}

fn bounds(items: &[Item]) -> Bounds {
    let mut result = Bounds::empty();
    for item in items {
        result.include_bounds(&item.bounds);
    }
    result
}

// Split on the longest spread of object centres. A median bounds recursion
// even when a single large feature dominates the byte budget.
fn partition(mut items: Vec<Item>, target: usize, parts: &mut Vec<Vec<Item>>) -> Result<()> {
    let bytes: usize = items.iter().map(|item| item.bytes).sum();
    // Do not place centimetre-scale fittings far from a tile centre shared
    // with a long deck. Tiny bevels may otherwise become collinear in f32.
    let disparate = bytes <= target && items.len() > 1 && {
        let centre = bounds(&items).center();
        items.iter().any(|item| {
            !item.feature.normals.is_empty()
                && (item.bounds.center() - centre).length() > 4096. * item.bounds.size().length()
        })
    };
    if (bytes <= target && !disparate) || items.len() <= 1 {
        ensure!(
            parts.len() < 4096,
            "Too many CAD tiles. Increase --tile-target-bytes"
        );
        parts.push(items);
        return Ok(());
    }
    let mut centers = Bounds::empty();
    for item in &items {
        centers.include(item.bounds.center());
    }
    let axes = centers.size().to_array();
    let axis = (0..3).max_by(|&i, &j| axes[i].total_cmp(&axes[j])).unwrap();
    let key = |item: &Item| item.bounds.center().to_array()[axis];
    let mid = items.len() / 2;
    items.select_nth_unstable_by(mid, |a, b| {
        key(a)
            .total_cmp(&key(b))
            .then_with(|| a.feature.handle.cmp(&b.feature.handle))
    });
    let rest = items.split_off(mid);
    partition(items, target, parts)?;
    partition(rest, target, parts)
}

fn volume([x, y, z]: Point) -> Value {
    json!({"box":[0,0,0,x,0,0,0,y,0,0,0,z]})
}

fn save(path: &Path, doc: &Value) -> Result<()> {
    let mut writer = std::io::BufWriter::new(fs::File::create_new(path)?);
    serde_json::to_writer(&mut writer, doc)?;
    writer.flush()?;
    Ok(())
}

// Separate local entry points let the desktop viewer open large datasets
// under its existing limits. Reuse the same GLBs and source coordinate frame.
const ZONE_BYTES: usize = 192 * 1024 * 1024;
const ZONE_CONTENTS: usize = 112;

fn zones(parts: Vec<Vec<Item>>) -> Vec<Vec<Vec<Item>>> {
    let mut result = Vec::new();
    let mut zone = Vec::new();
    let mut used = 0;
    for part in parts {
        let size = part.iter().map(|i| i.bytes).sum::<usize>() + 4096;
        if !zone.is_empty() && (zone.len() == ZONE_CONTENTS || used + size > ZONE_BYTES) {
            result.push(std::mem::take(&mut zone));
            used = 0;
        }
        used += size;
        zone.push(part);
    }
    if !zone.is_empty() {
        result.push(zone);
    }
    result
}

fn entry(frame: &Value, centre: Point, half: Point, children: &[Value]) -> Value {
    let error = half.into_iter().fold(0., f64::max);
    let mut box_volume = volume(half);
    for (i, x) in centre.into_iter().enumerate() {
        box_volume["box"][i] = json!(x);
    }
    json!({
        "asset":{"version":"1.1","generator":"ifc_to_3dtiles cad-tiles"},
        "extras":frame, "geometricError":error,
        "root":{"boundingVolume":box_volume,"geometricError":error,"refine":"ADD","children":children}
    })
}

pub fn write_tiles(input: &Path, output: &Path, tile_target_bytes: usize) -> Result<()> {
    ensure!(
        (1024..=256 * 1024 * 1024).contains(&tile_target_bytes),
        "Tile target must be between 1 KiB and 256 MiB"
    );
    let (_, scene) = read_scene(input, output, 4 * MAX_VERTICES)?;
    let Scene {
        features,
        metadata,
        units_to_meters: scale,
    } = scene;
    ensure!(scale.is_finite() && scale > 0., "Invalid CAD units");
    let mut items = Vec::new();
    let mut omitted = Vec::new();
    for f in features {
        let mut b = Bounds::empty();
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
            b.include(Vec3::new(x, y, z));
        }
        if !b.is_valid() {
            omitted.push(f);
            continue;
        }
        ensure!(
            f.segments.len() * 2 + f.triangles.len() * 3 <= MAX_VERTICES,
            "CAD object {} exceeds per-tile vertex limit",
            f.handle
        );
        items.push(Item {
            bytes: f.segments.len() * 48 + f.triangles.len() * 108,
            bounds: b,
            feature: f,
        });
    }
    // Hidden or unsupported graphics are audited once, without creating
    // fictitious positions for them in the spatial index.
    let (mut summary, _) = encode(
        Scene {
            features: omitted,
            metadata,
            units_to_meters: scale,
        },
        input,
    )?;
    summary["unrendered"] = summary["entities"].take();
    summary.as_object_mut().unwrap().remove("entities");
    fs::create_dir_all(output)?;
    if items.is_empty() {
        save(&output.join("cad_report.json"), &summary)?;
        anyhow::bail!(
            "No supported visible geometry in {}. See cad_report.json",
            input.display()
        );
    }
    let origin = bounds(&items).center();
    let mut parts = Vec::new();
    partition(items, tile_target_bytes, &mut parts)?;
    fs::create_dir(output.join("tiles"))?;
    let mut children = Vec::new();
    let mut manifest = Vec::new();
    let mut root_half = [0_f64; 3];
    let mut total = 0;
    let groups = zones(parts);
    let zoned = groups.len() > 1;
    let mut entries = Vec::new();
    let mut frame = json!({"origin_wcs":origin.to_array(),"units_to_meters":scale,"coordinates":"local Z-up metres","georeferenced":false,
        "approximate_colors":summary["metadata"]["format"]=="DGN V8"});
    for (zone, group) in groups.into_iter().enumerate() {
        let folder = if zoned {
            format!("tiles/zone_{zone:03}")
        } else {
            "tiles".to_owned()
        };
        if zoned {
            fs::create_dir(output.join(&folder))?;
        }
        let mut local = Vec::new();
        let mut region = Bounds::empty();
        let mut zone_bytes = 0;
        let mut zone_partial = 0;
        for part in group {
            let index = children.len();
            let b = bounds(&part);
            let center = b.center();
            let shift = ((center - origin) * scale).to_array();
            let half = b
                .size()
                .to_array()
                .map(|v| v * 0.5 * scale * (1. + f32::EPSILON as f64) + 0.0001);
            for i in 0..3 {
                let extent = shift[i].abs() + half[i];
                ensure!(extent.is_finite(), "Invalid CAD tile bounds");
                root_half[i] = root_half[i].max(extent);
            }
            let (report, glb) = encode(
                Scene {
                    features: part.into_iter().map(|i| i.feature).collect(),
                    units_to_meters: scale,
                    metadata: json!({"source_report":if zoned {"../../cad_report.json"}else{"../cad_report.json"}}),
                },
                input,
            )?;
            ensure!(
                !glb.is_empty(),
                "Empty CAD tile after coordinate conversion"
            );
            let uri = format!("{folder}/part_{index:05}.glb");
            let stats = format!("{folder}/part_{index:05}.json");
            fs::File::create_new(output.join(&uri))?.write_all(&glb)?;
            save(&output.join(&stats), &report)?;
            let [x, y, z] = shift;
            children.push(json!({
                "boundingVolume":volume(half),"geometricError":0,
                "transform":[1,0,0,0,0,1,0,0,0,0,1,0,x,y,z,1],
                "content":{"uri":uri},"extras":{"report":stats}
            }));
            if zoned {
                let mut tile = children[index].clone();
                tile["content"]["uri"] = json!(format!("part_{index:05}.glb"));
                tile["extras"]["report"] = json!(format!("part_{index:05}.json"));
                local.push(tile);
                let delta = Vec3::new(x, y, z);
                let size = Vec3::new(half[0], half[1], half[2]);
                region.include(delta - size);
                region.include(delta + size);
                zone_bytes += glb.len();
                zone_partial += report["partial_count"].as_u64().unwrap();
            }
            for key in [
                "entity_count",
                "rendered_count",
                "partial_count",
                "unsupported_count",
                "segment_count",
                "triangle_count",
            ] {
                summary[key] =
                    json!(summary[key].as_u64().unwrap() + report[key].as_u64().unwrap());
            }
            manifest.push(json!({"uri":uri,"report":stats,"bytes":glb.len(),"origin_wcs":center.to_array(),
            "rendered_count":report["rendered_count"],"triangle_count":report["triangle_count"],"segment_count":report["segment_count"]}));
            total += glb.len();
        }
        if zoned {
            let uri = format!("{folder}/tileset.json");
            let mut info = frame.clone();
            info["partial_count"] = json!(zone_partial);
            info["zone"] = json!(zone);
            let centre = region.center().to_array();
            let half = region.size().to_array().map(|n| n * 0.5 + 1e-6);
            save(&output.join(&uri), &entry(&info, centre, half, &local))?;
            entries.push(json!({"uri":uri,"tile_count":local.len(),"bytes":zone_bytes,"partial_count":zone_partial}));
        }
    }
    summary
        .as_object_mut()
        .unwrap()
        .extend(frame.as_object().unwrap().clone());
    summary["tile_count"] = json!(children.len());
    summary["tile_target_bytes"] = json!(tile_target_bytes);
    summary["glb_bytes"] = json!(total);
    summary["tiles"] = Value::Array(manifest);
    summary["zones"] = Value::Array(entries);
    save(&output.join("cad_report.json"), &summary)?;
    frame["partial_count"] = summary["partial_count"].clone();
    frame["unsupported_count"] = summary["unsupported_count"].clone();
    // Write the entry point last so it always points to complete GLBs.
    save(
        &output.join("tileset.json"),
        &entry(&frame, [0.; 3], root_half, &children),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item(bytes: usize) -> Vec<Item> {
        vec![Item {
            bytes,
            feature: Feature::default(),
            bounds: Bounds::empty(),
        }]
    }
    #[test]
    fn local_entries_keep_every_tile_once_and_respect_limits() {
        let parts = zones(vec![item(20), item(ZONE_BYTES), item(200)]);
        assert_eq!(parts.iter().map(Vec::len).collect::<Vec<_>>(), [1, 1, 1]);
        let parts = zones((0..ZONE_CONTENTS + 1).map(|_| item(1000)).collect());
        assert_eq!(
            parts.iter().map(Vec::len).collect::<Vec<_>>(),
            [ZONE_CONTENTS, 1]
        );
    }
}
