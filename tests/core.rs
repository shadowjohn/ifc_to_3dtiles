use std::path::Path;

use ifc_to_3dtiles::{
    b3dm,
    convert::{ConvertOptions, NormalMode, median_origin},
    crs,
    geometry::{self, Mesh, MeshBuildOptions},
    glb_tiles::{GlbToTilesOptions, glb_bounds_from_bytes},
    model::StyleTable,
    normal_overrides::NormalOverrideConfig,
    revit::{
        RevitVersion, detect_revit_installations_in_roots, missing_revit_installation_message,
        revit_installation_from_exe,
    },
    rvt_job::{RvtExportJob, RvtExportOptions},
    step::{StepIndex, decode_ifc_string},
};

#[test]
fn normal_override_config_rejects_nonflat_default_duplicate_or_empty_global_ids() {
    let config = NormalOverrideConfig::from_json(
        r#"{
          "schema_version": 1,
          "default_profile": "flat",
          "overrides": [{"global_id":"CABLEGUID","profile":"full_smooth"}]
        }"#,
    )
    .expect("valid config");

    assert_eq!(config.schema_version, 1);
    assert_eq!(config.overrides.len(), 1);
    assert!(
        NormalOverrideConfig::from_json(
            r#"{"schema_version":1,"default_profile":"full_smooth","overrides":[]}"#
        )
        .is_err()
    );
    assert!(
        NormalOverrideConfig::from_json(
            r#"{
          "schema_version":1,"default_profile":"flat","overrides":[
            {"global_id":"CABLEGUID","profile":"full_smooth"},
            {"global_id":"CABLEGUID","profile":"full_smooth"}
          ]
        }"#
        )
        .is_err()
    );
    assert!(NormalOverrideConfig::from_json(
        r#"{"schema_version":1,"default_profile":"flat","overrides":[{"global_id":" ","profile":"full_smooth"}]}"#
    )
    .is_err());
}

#[test]
fn normal_override_resolution_reports_missing_ambiguous_and_disabled_entries() {
    let config = NormalOverrideConfig::from_json(
        r#"{
          "schema_version": 1,
          "default_profile": "flat",
          "overrides": [
            {"global_id":"MATCHED","profile":"full_smooth"},
            {"global_id":"MISSING","profile":"full_smooth"},
            {"global_id":"AMBIGUOUS","profile":"full_smooth"},
            {"global_id":"DISABLED","profile":"full_smooth","enabled":false}
          ]
        }"#,
    )
    .expect("valid config");

    let resolution = config.resolve(
        Path::new("normal-overrides.json"),
        ["MATCHED", "AMBIGUOUS", "AMBIGUOUS", "DISABLED"].map(str::to_string),
    );

    assert!(resolution.selected_global_ids.contains("MATCHED"));
    assert_eq!(resolution.report.summary.matched, 1);
    assert_eq!(resolution.report.summary.missing, 1);
    assert_eq!(resolution.report.summary.ambiguous, 1);
    assert_eq!(resolution.report.summary.disabled, 1);
}

#[test]
fn selective_full_smoothing_changes_only_the_selected_feature_batch() {
    let mut mesh = Mesh::new();
    mesh.positions = vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [3.0, 0.0, 0.0],
        [4.0, 0.0, 0.0],
        [3.0, 1.0, 0.0],
        [3.0, 0.0, 0.0],
        [3.0, 1.0, 0.0],
        [3.0, 0.0, 1.0],
    ];
    mesh.normals = vec![
        [0.0, 0.0, 1.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
    ];
    mesh.colors = vec![[1.0, 1.0, 1.0, 1.0]; 12];
    mesh.batch_ids = vec![0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1];

    let selected = std::collections::HashSet::from([0_u16]);
    let hybrid = mesh.with_smoothed_normals_for_batches(1e-6, 180.0, &selected);

    assert_ne!(hybrid.normals[0], mesh.normals[0]);
    assert_eq!(&hybrid.normals[6..12], &mesh.normals[6..12]);
}

#[test]
fn cesium_template_disables_dynamic_environment_maps_without_disabling_lighting() {
    let html = std::fs::read_to_string(Path::new("out").join("html_template").join("index.html"))
        .expect("cesium html template");

    assert!(html.contains("function disableDynamicEnvironmentMap(tileset)"));
    assert!(html.contains("environmentMapOptions: { enabled: false }"));
    assert!(html.contains("environmentMapManager.enabled = false"));
    assert!(html.contains("disableDynamicEnvironmentMap(tileset);"));
    assert!(html.contains("viewer.scene.highDynamicRange = true"));
    assert!(html.contains("postProcessStages.tonemapper"));
    assert!(html.contains("imageBasedLightingFactor"));
}

#[test]
fn cesium_template_exposes_showcase_visual_aids_and_glb_clean_edges_with_json_fallback() {
    let html = std::fs::read_to_string(Path::new("out").join("html_template").join("index.html"))
        .expect("cesium html template");
    let config = std::fs::read_to_string(Path::new("out").join("html_template").join("config.js"))
        .expect("viewer config");

    assert!(config.contains("displayPreset: \"default\""));
    assert!(config.contains("displayPreset: \"default\",      // default | autodesk | showcase"));
    assert!(config.contains("roadSurfaceFallback: false"));
    assert!(config.contains("roadLineFallback: false"));
    assert!(config.contains("waterPreset: \"off\""));
    assert!(config.contains("cleanEdgeRenderer: \"glb\""));
    assert!(config.contains("cleanEdgeJsonMaxEdges: 8000"));

    assert!(html.contains("<option value=\"showcase\">展示美化</option>"));
    assert!(html.contains("id=\"roadSurfaceToggle\""));
    assert!(html.contains("id=\"roadLineToggle\""));
    assert!(html.contains("showCleanEdgeOverlayForAllJson"));
    assert!(html.contains("DEFAULT_CLEAN_EDGE_JSON_MAX_EDGES"));
    assert!(html.contains("getCleanEdgeCountFromReport"));
    assert!(html.contains("edgeCount > appState.cleanEdgeJsonMaxEdges"));
    assert!(html.contains("createRoadSurfaceFallback"));
    assert!(html.contains("createRoadLineFallback"));
    assert!(html.contains("resolveWaterHeight"));
}

#[test]
fn step_index_handles_multiline_entities_and_wrapped_strings() {
    let ifc = "ISO-10303-21;\nDATA;\n#1=IFCBUILDINGELEMENTPROXY('abc',#2,'','0\n, DJB-M-SU-\\X2\\76E36E2C\\X0\\.dgn, Default:5317',$,#3,#4,$,$);\n#2=IFCOWNERHISTORY();\nENDSEC;";
    let index = StepIndex::parse(ifc);

    let entity = index.entity(1).expect("entity #1");

    assert_eq!(entity.type_name, "IFCBUILDINGELEMENTPROXY");
    assert_eq!(
        decode_ifc_string("'DJB-M-SU-\\X2\\76E36E2C\\X0\\'"),
        "DJB-M-SU-監測"
    );
    assert!(index.body(entity).contains("Default:5317"));
}

#[test]
fn mesh_edge_diagnostics_hides_coplanar_edges_and_keeps_creases_and_item_boundaries() {
    let mut mesh = Mesh::new();
    push_test_triangle(
        &mut mesh,
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        10,
    );
    push_test_triangle(
        &mut mesh,
        [0.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        10,
    );
    push_test_triangle(
        &mut mesh,
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 1.0],
        [1.0, 1.0, 0.0],
        10,
    );
    push_test_triangle(
        &mut mesh,
        [2.0, 0.0, 0.0],
        [3.0, 0.0, 0.0],
        [3.0, 1.0, 0.0],
        20,
    );
    push_test_triangle(
        &mut mesh,
        [2.0, 0.0, 0.0],
        [3.0, 1.0, 0.0],
        [2.0, 1.0, 0.0],
        21,
    );

    let diagnostics = mesh.edge_diagnostics(25.0, 1e-6);

    assert_eq!(diagnostics.triangle_count, 5);
    assert_eq!(diagnostics.boundary_edge_count, 9);
    assert_eq!(diagnostics.crease_edge_count, 1);
    assert_eq!(diagnostics.coplanar_shared_edge_count, 1);
    assert_eq!(diagnostics.item_boundary_edge_count, 1);
    assert_eq!(diagnostics.clean_edge_count, 11);
    assert_eq!(diagnostics.all_triangle_edge_count, 15);
    assert!(
        diagnostics
            .clean_edges
            .iter()
            .any(|edge| edge.kind == geometry::CleanEdgeKind::Crease)
    );
    assert!(
        diagnostics
            .clean_edges
            .iter()
            .any(|edge| edge.kind == geometry::CleanEdgeKind::ItemBoundary)
    );
}

#[test]
fn mesh_edge_diagnostics_filters_short_edges_and_keeps_material_boundaries() {
    let mut mesh = Mesh::new();
    push_colored_test_triangle(
        &mut mesh,
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        10,
        [0.5, 0.5, 0.5, 1.0],
    );
    push_colored_test_triangle(
        &mut mesh,
        [0.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        10,
        [0.8, 0.2, 0.2, 1.0],
    );
    push_colored_test_triangle(
        &mut mesh,
        [5.0, 0.0, 0.0],
        [5.001, 0.0, 0.0],
        [5.0, 0.001, 0.0],
        10,
        [0.5, 0.5, 0.5, 1.0],
    );

    let diagnostics = mesh.edge_diagnostics_with_options(geometry::EdgeDiagnosticOptions {
        crease_angle_deg: 30.0,
        tolerance: 1e-6,
        min_edge_length: 0.01,
    });

    assert_eq!(diagnostics.triangle_count, 3);
    assert_eq!(diagnostics.material_boundary_edge_count, 1);
    assert_eq!(diagnostics.removed_short_edge_count, 3);
    assert_eq!(diagnostics.coplanar_shared_edge_count, 0);
    assert!(
        diagnostics
            .clean_edges
            .iter()
            .any(|edge| { edge.kind == geometry::CleanEdgeKind::MaterialBoundary })
    );
    assert!(diagnostics.clean_edges.iter().all(|edge| {
        let dx = edge.end[0] - edge.start[0];
        let dy = edge.end[1] - edge.start[1];
        let dz = edge.end[2] - edge.start[2];
        (dx * dx + dy * dy + dz * dz).sqrt() >= 0.01
    }));
}

#[test]
fn style_table_resolves_ifc_styled_item_rgb() {
    let ifc = "\
#10=IFCCOLOURRGB($,0.25,0.5,0.75);
#11=IFCSURFACESTYLESHADING(#10);
#12=IFCSURFACESTYLE($,.BOTH.,(#11));
#13=IFCPRESENTATIONSTYLEASSIGNMENT((#12));
#14=IFCSTYLEDITEM(#99,(#13),$);
";
    let index = StepIndex::parse(ifc);
    let styles = StyleTable::from_index(&index);

    assert_eq!(styles.color_for_item(99), Some([0.25, 0.5, 0.75, 1.0]));
}

#[test]
fn style_table_resolves_ifc_surface_style_rendering_rgb() {
    let ifc = "\
#10=IFCCOLOURRGB($,0.75,0.7,0.65);
#11=IFCSURFACESTYLERENDERING(#10,0.,$,$,$,$,IFCNORMALISEDRATIOMEASURE(0.5),IFCSPECULAREXPONENT(128.),.NOTDEFINED.);
#12=IFCSURFACESTYLE('rendering style',.BOTH.,(#11));
#13=IFCPRESENTATIONSTYLEASSIGNMENT((#12));
#14=IFCSTYLEDITEM(#99,(#13),$);
";
    let index = StepIndex::parse(ifc);
    let styles = StyleTable::from_index(&index);

    assert_eq!(styles.color_for_item(99), Some([0.75, 0.7, 0.65, 1.0]));
}

#[test]
fn b3dm_header_uses_padded_sections_and_batch_length() {
    let glb = vec![0x67, 0x6c, 0x54, 0x46, 2, 0, 0, 0, 12, 0, 0, 0];
    let batch = serde_json::json!({
        "global_id": ["a", "b"],
        "ifc_step_id": [1, 2]
    });

    let bytes = b3dm::build_b3dm(&glb, 2, &batch).expect("b3dm");

    assert_eq!(&bytes[0..4], b"b3dm");
    assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()), 1);
    assert_eq!(
        u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize,
        bytes.len()
    );
    assert_eq!(
        (28 + u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize) % 8,
        0
    );
}

#[test]
fn glb_bounds_are_extracted_from_position_accessors() {
    let glb = minimal_glb_with_bounds(&[[-10.0, -2.0, -3.0], [1.0, 2.0, 3.0]]);

    let bounds = glb_bounds_from_bytes(&glb).expect("glb bounds");

    assert_eq!(bounds.min.to_array(), [-10.0, -2.0, -3.0]);
    assert_eq!(bounds.max.to_array(), [1.0, 2.0, 3.0]);
}

#[test]
fn glb_to_3dtiles_wraps_single_glb_at_wgs84_anchor() {
    let temp = tempfile::tempdir().expect("tempdir");
    let input = temp.path().join("terrain.glb");
    std::fs::write(
        &input,
        minimal_glb_with_bounds(&[[-137.0, -0.5, -128.0], [128.0, 1.0, 128.0]]),
    )
    .expect("write glb fixture");
    let output = temp.path().join("out");

    let out_dir = ifc_to_3dtiles::glb_tiles::glb_to_3dtiles(&GlbToTilesOptions {
        input,
        output,
        longitude: 120.644660,
        latitude: 24.102594,
        height: 0.0,
        tile_target_bytes: 2_800_000,
        overwrite: true,
    })
    .expect("wrap glb");

    assert!(out_dir.join("tiles").join("tile_0000.b3dm").is_file());
    assert!(out_dir.join("tileset.json").is_file());
    assert!(out_dir.join("glb_3dtiles_report.json").is_file());

    let tileset: serde_json::Value =
        serde_json::from_slice(&std::fs::read(out_dir.join("tileset.json")).expect("tileset"))
            .expect("tileset json");
    assert_eq!(
        tileset["root"]["children"][0]["content"]["uri"],
        "tiles/tile_0000.b3dm"
    );
    assert_eq!(
        tileset["root"]["boundingVolume"]["box"][0],
        serde_json::json!(-4.5)
    );
    assert_eq!(
        tileset["root"]["transform"][12],
        serde_json::json!(crs::ecef_from_lon_lat_height(120.644660, 24.102594, 0.0)[0])
    );
}

#[test]
fn glb_to_3dtiles_root_transform_is_enu_and_reports_viewer_z_up_content() {
    let temp = tempfile::tempdir().expect("tempdir");
    let input = temp.path().join("terrain.glb");
    std::fs::write(
        &input,
        minimal_glb_with_bounds(&[[0.0, 0.0, 0.0], [1.0, 2.0, 3.0]]),
    )
    .expect("write glb fixture");
    let output = temp.path().join("out");

    let out_dir = ifc_to_3dtiles::glb_tiles::glb_to_3dtiles(&GlbToTilesOptions {
        input,
        output,
        longitude: 0.0,
        latitude: 0.0,
        height: 0.0,
        tile_target_bytes: 2_800_000,
        overwrite: true,
    })
    .expect("wrap glb");

    let tileset: serde_json::Value =
        serde_json::from_slice(&std::fs::read(out_dir.join("tileset.json")).expect("tileset"))
            .expect("tileset json");
    let transform = tileset["root"]["transform"].as_array().expect("transform");
    assert_eq!(transform[1], serde_json::json!(1.0));
    assert_eq!(transform[6], serde_json::json!(1.0));
    assert_eq!(transform[8], serde_json::json!(1.0));

    let report: serde_json::Value = serde_json::from_slice(
        &std::fs::read(out_dir.join("glb_3dtiles_report.json")).expect("report"),
    )
    .expect("report json");
    assert_eq!(report["source_up_axis"], "gltf-y-up");
    assert_eq!(report["viewer_content_up_axis"], "z");
}

#[test]
fn glb_to_3dtiles_applies_node_transform_to_bounds() {
    let temp = tempfile::tempdir().expect("tempdir");
    let input = temp.path().join("translated.glb");
    std::fs::write(
        &input,
        minimal_translated_glb(&[[0.0, 0.0, 0.0], [1.0, 2.0, 3.0]], [10.0, 20.0, 30.0]),
    )
    .expect("write translated glb fixture");
    let output = temp.path().join("out");

    let out_dir = ifc_to_3dtiles::glb_tiles::glb_to_3dtiles(&GlbToTilesOptions {
        input,
        output,
        longitude: 120.644660,
        latitude: 24.102594,
        height: 0.0,
        tile_target_bytes: 2_800_000,
        overwrite: true,
    })
    .expect("wrap translated glb");

    let tileset: serde_json::Value =
        serde_json::from_slice(&std::fs::read(out_dir.join("tileset.json")).expect("tileset"))
            .expect("tileset json");
    assert_eq!(
        tileset["root"]["boundingVolume"]["box"][0],
        serde_json::json!(10.5)
    );
    assert_eq!(
        tileset["root"]["boundingVolume"]["box"][1],
        serde_json::json!(21.0)
    );
    assert_eq!(
        tileset["root"]["boundingVolume"]["box"][2],
        serde_json::json!(31.5)
    );
    assert_eq!(
        tileset["root"]["children"][0]["boundingVolume"]["box"][0],
        serde_json::json!(10.5)
    );
}

#[test]
fn glb_to_3dtiles_splits_primitives_by_target_size() {
    let temp = tempfile::tempdir().expect("tempdir");
    let input = temp.path().join("split.glb");
    std::fs::write(&input, minimal_split_glb()).expect("write split glb fixture");
    let output = temp.path().join("out");

    let out_dir = ifc_to_3dtiles::glb_tiles::glb_to_3dtiles(&GlbToTilesOptions {
        input,
        output,
        longitude: 120.644660,
        latitude: 24.102594,
        height: 0.0,
        tile_target_bytes: 48,
        overwrite: true,
    })
    .expect("split glb");

    assert!(out_dir.join("tiles").join("tile_0000.b3dm").is_file());
    assert!(out_dir.join("tiles").join("tile_0001.b3dm").is_file());

    let tileset: serde_json::Value =
        serde_json::from_slice(&std::fs::read(out_dir.join("tileset.json")).expect("tileset"))
            .expect("tileset json");
    assert_eq!(tileset["root"]["children"].as_array().unwrap().len(), 2);
    assert_eq!(
        tileset["root"]["children"][0]["boundingVolume"]["box"][0],
        serde_json::json!(1.5)
    );
    assert_eq!(
        tileset["root"]["children"][1]["boundingVolume"]["box"][0],
        serde_json::json!(1.5)
    );

    let report: serde_json::Value = serde_json::from_slice(
        &std::fs::read(out_dir.join("glb_3dtiles_report.json")).expect("report"),
    )
    .expect("report json");
    assert_eq!(report["tile_count"], 2);
    assert_eq!(report["tile_target_bytes"], 48);
    assert_eq!(report["tiles"][0]["primitive_count"], 1);
}

#[test]
fn glb_to_3dtiles_splits_oversized_indexed_primitives() {
    let temp = tempfile::tempdir().expect("tempdir");
    let input = temp.path().join("indexed.glb");
    std::fs::write(&input, minimal_indexed_split_glb()).expect("write indexed glb fixture");
    let output = temp.path().join("out");

    let out_dir = ifc_to_3dtiles::glb_tiles::glb_to_3dtiles(&GlbToTilesOptions {
        input,
        output,
        longitude: 120.644660,
        latitude: 24.102594,
        height: 0.0,
        tile_target_bytes: 40,
        overwrite: true,
    })
    .expect("split indexed glb");

    assert!(out_dir.join("tiles").join("tile_0000.b3dm").is_file());
    assert!(out_dir.join("tiles").join("tile_0001.b3dm").is_file());

    let report: serde_json::Value = serde_json::from_slice(
        &std::fs::read(out_dir.join("glb_3dtiles_report.json")).expect("report"),
    )
    .expect("report json");
    assert_eq!(report["tile_count"], 2);
    assert_eq!(report["tiles"][0]["primitive_count"], 1);
    assert_eq!(report["tiles"][1]["primitive_count"], 1);
}

#[test]
fn epsg_3826_origin_converts_to_central_meridian() {
    let lon_lat = crs::project_to_wgs84(3826, 250000.0, 0.0).expect("project");

    assert!((lon_lat.lon_deg - 121.0).abs() < 1e-8);
    assert!(lon_lat.lat_deg.abs() < 1e-8);
}

#[test]
fn common_source_epsg_codes_project_to_wgs84() {
    let cases = [
        (3825, 250000.0, 0.0, 119.0, 0.0),
        (3826, 250000.0, 0.0, 121.0, 0.0),
        (3827, 250000.0, 0.0, 119.0, 0.0),
        (3828, 250000.0, 0.0, 121.0, 0.0),
        (4326, 121.5, 24.25, 121.5, 24.25),
        (3857, 0.0, 0.0, 0.0, 0.0),
    ];

    for (epsg, x, y, expected_lon, expected_lat) in cases {
        let lon_lat = crs::project_to_wgs84(epsg, x, y).expect("project");
        assert!(
            (lon_lat.lon_deg - expected_lon).abs() < 1e-8,
            "EPSG:{epsg} lon {} != {expected_lon}",
            lon_lat.lon_deg
        );
        assert!(
            (lon_lat.lat_deg - expected_lat).abs() < 1e-8,
            "EPSG:{epsg} lat {} != {expected_lat}",
            lon_lat.lat_deg
        );
    }
}

#[test]
fn unsupported_source_epsg_lists_common_choices() {
    let error = crs::project_to_wgs84(9999, 0.0, 0.0).expect_err("unsupported epsg");
    let message = error.to_string();

    assert!(message.contains("EPSG:3825"));
    assert!(message.contains("EPSG:3826"));
    assert!(message.contains("EPSG:3827"));
    assert!(message.contains("EPSG:3828"));
    assert!(message.contains("EPSG:4326"));
    assert!(message.contains("EPSG:3857"));
}

#[test]
fn faceted_brep_cube_generates_twelve_triangles() {
    let ifc = "\
#1=IFCCARTESIANPOINT((0.,0.,0.));
#2=IFCCARTESIANPOINT((1.,0.,0.));
#3=IFCCARTESIANPOINT((1.,1.,0.));
#4=IFCCARTESIANPOINT((0.,1.,0.));
#5=IFCCARTESIANPOINT((0.,0.,1.));
#6=IFCCARTESIANPOINT((1.,0.,1.));
#7=IFCCARTESIANPOINT((1.,1.,1.));
#8=IFCCARTESIANPOINT((0.,1.,1.));
#11=IFCPOLYLOOP((#1,#2,#3,#4));
#12=IFCPOLYLOOP((#5,#8,#7,#6));
#13=IFCPOLYLOOP((#1,#5,#6,#2));
#14=IFCPOLYLOOP((#2,#6,#7,#3));
#15=IFCPOLYLOOP((#3,#7,#8,#4));
#16=IFCPOLYLOOP((#4,#8,#5,#1));
#21=IFCFACEOUTERBOUND(#11,.T.);
#22=IFCFACEOUTERBOUND(#12,.T.);
#23=IFCFACEOUTERBOUND(#13,.T.);
#24=IFCFACEOUTERBOUND(#14,.T.);
#25=IFCFACEOUTERBOUND(#15,.T.);
#26=IFCFACEOUTERBOUND(#16,.T.);
#31=IFCFACE((#21));
#32=IFCFACE((#22));
#33=IFCFACE((#23));
#34=IFCFACE((#24));
#35=IFCFACE((#25));
#36=IFCFACE((#26));
#40=IFCCLOSEDSHELL((#31,#32,#33,#34,#35,#36));
#50=IFCFACETEDBREP(#40);
";
    let index = StepIndex::parse(ifc);
    let mesh = geometry::mesh_faceted_brep(
        &index,
        50,
        &geometry::Mat4::identity(),
        MeshBuildOptions {
            batch_id: 7,
            color: [1.0, 0.0, 0.0, 1.0],
        },
    )
    .expect("mesh");

    assert_eq!(mesh.triangle_count(), 12);
    assert!(
        mesh.positions
            .iter()
            .all(|p| p.iter().all(|v| v.is_finite()))
    );
    assert!(mesh.batch_ids.iter().all(|id| *id == 7));
}

#[test]
fn concave_polyloop_does_not_emit_triangles_across_opening() {
    let ifc = "\
#1=IFCCARTESIANPOINT((0.,0.,0.));
#2=IFCCARTESIANPOINT((4.,0.,0.));
#3=IFCCARTESIANPOINT((4.,4.,0.));
#4=IFCCARTESIANPOINT((3.,4.,0.));
#5=IFCCARTESIANPOINT((3.,1.,0.));
#6=IFCCARTESIANPOINT((1.,1.,0.));
#7=IFCCARTESIANPOINT((1.,4.,0.));
#8=IFCCARTESIANPOINT((0.,4.,0.));
#11=IFCPOLYLOOP((#1,#2,#3,#4,#5,#6,#7,#8));
#21=IFCFACEOUTERBOUND(#11,.T.);
#31=IFCFACE((#21));
#40=IFCCLOSEDSHELL((#31));
#50=IFCFACETEDBREP(#40);
";
    let index = StepIndex::parse(ifc);
    let mesh = geometry::mesh_faceted_brep(
        &index,
        50,
        &geometry::Mat4::identity(),
        MeshBuildOptions {
            batch_id: 7,
            color: [1.0, 0.0, 0.0, 1.0],
        },
    )
    .expect("mesh");

    assert_eq!(mesh.triangle_count(), 6);
    for triangle in mesh.positions.chunks_exact(3) {
        let center_x = (triangle[0][0] + triangle[1][0] + triangle[2][0]) / 3.0;
        let center_y = (triangle[0][1] + triangle[1][1] + triangle[2][1]) / 3.0;
        assert!(
            !(center_x > 1.0 && center_x < 3.0 && center_y > 1.0 && center_y < 4.0),
            "triangle crossed concave opening: {triangle:?}"
        );
    }
}

#[test]
fn shell_based_surface_model_generates_triangles() {
    let ifc = "\
#1=IFCCARTESIANPOINT((0.,0.,0.));
#2=IFCCARTESIANPOINT((1.,0.,0.));
#3=IFCCARTESIANPOINT((1.,1.,0.));
#4=IFCCARTESIANPOINT((0.,1.,0.));
#11=IFCPOLYLOOP((#1,#2,#3,#4));
#21=IFCFACEOUTERBOUND(#11,.T.);
#31=IFCFACE((#21));
#40=IFCOPENSHELL((#31));
#50=IFCSHELLBASEDSURFACEMODEL((#40));
";
    let index = StepIndex::parse(ifc);
    let mesh = geometry::mesh_shell_based_surface_model(
        &index,
        50,
        &geometry::Mat4::identity(),
        MeshBuildOptions {
            batch_id: 3,
            color: [0.0, 1.0, 0.0, 1.0],
        },
    )
    .expect("surface model mesh");

    assert_eq!(mesh.triangle_count(), 2);
    assert!(mesh.batch_ids.iter().all(|id| *id == 3));
}

#[test]
fn face_based_surface_model_generates_triangles() {
    let ifc = "\
#1=IFCCARTESIANPOINT((0.,0.,0.));
#2=IFCCARTESIANPOINT((1.,0.,0.));
#3=IFCCARTESIANPOINT((1.,1.,0.));
#4=IFCCARTESIANPOINT((0.,1.,0.));
#11=IFCPOLYLOOP((#1,#2,#3,#4));
#21=IFCFACEOUTERBOUND(#11,.T.);
#31=IFCFACE((#21));
#40=IFCCONNECTEDFACESET((#31));
#50=IFCFACEBASEDSURFACEMODEL((#40));
";
    let index = StepIndex::parse(ifc);
    let mesh = geometry::mesh_face_based_surface_model(
        &index,
        50,
        &geometry::Mat4::identity(),
        MeshBuildOptions {
            batch_id: 4,
            color: [0.0, 0.0, 1.0, 1.0],
        },
    )
    .expect("face based surface model mesh");

    assert_eq!(mesh.triangle_count(), 2);
    assert!(mesh.batch_ids.iter().all(|id| *id == 4));
}

#[test]
fn arbitrary_profile_with_voids_extrusion_generates_mesh() {
    let ifc = "\
#1=IFCCARTESIANPOINT((0.,0.,0.));
#2=IFCDIRECTION((0.,0.,1.));
#3=IFCDIRECTION((1.,0.,0.));
#4=IFCAXIS2PLACEMENT3D(#1,#2,#3);
#10=IFCCARTESIANPOINT((0.,0.));
#11=IFCCARTESIANPOINT((4.,0.));
#12=IFCCARTESIANPOINT((4.,4.));
#13=IFCCARTESIANPOINT((0.,4.));
#14=IFCPOLYLINE((#10,#11,#12,#13,#10));
#20=IFCCARTESIANPOINT((1.,1.));
#21=IFCCARTESIANPOINT((1.,3.));
#22=IFCCARTESIANPOINT((3.,3.));
#23=IFCCARTESIANPOINT((3.,1.));
#24=IFCPOLYLINE((#20,#21,#22,#23,#20));
#30=IFCARBITRARYPROFILEDEFWITHVOIDS(.AREA.,'Opening panel',#14,(#24));
#31=IFCEXTRUDEDAREASOLID(#30,#4,#2,0.25);
";
    let index = StepIndex::parse(ifc);
    let mesh = geometry::mesh_extruded_area_solid(
        &index,
        31,
        &geometry::Mat4::identity(),
        MeshBuildOptions {
            batch_id: 6,
            color: [1.0, 1.0, 1.0, 1.0],
        },
    )
    .expect("arbitrary profile mesh");

    assert!(
        mesh.triangle_count() > 0,
        "arbitrary profile with voids should not be skipped"
    );
    assert!(mesh.batch_ids.iter().all(|id| *id == 6));
    let top_triangles = mesh
        .positions
        .chunks_exact(3)
        .filter(|triangle| triangle.iter().all(|point| (point[2] - 0.25).abs() < 1e-9))
        .count();
    assert!(top_triangles > 0, "top cap should be triangulated");
    for triangle in mesh.positions.chunks_exact(3) {
        let center_x = (triangle[0][0] + triangle[1][0] + triangle[2][0]) / 3.0;
        let center_y = (triangle[0][1] + triangle[1][1] + triangle[2][1]) / 3.0;
        let on_cap = triangle
            .iter()
            .all(|point| point[2].abs() < 1e-9 || (point[2] - 0.25).abs() < 1e-9);
        if on_cap
            && triangle
                .iter()
                .all(|point| (point[2] - triangle[0][2]).abs() < 1e-9)
        {
            assert!(
                !(center_x > 1.0 && center_x < 3.0 && center_y > 1.0 && center_y < 3.0),
                "cap triangle crossed profile void: {triangle:?}"
            );
        }
    }
}

#[test]
fn projected_coordinate_detection_sees_absolute_ifc_vertices() {
    let ifc = "\
#1=IFCCARTESIANPOINT((292153.211476,2785320.469154,24.486251));
#2=IFCCARTESIANPOINT((292154.0,2785321.0,24.0));
#3=IFCCARTESIANPOINT((292155.0,2785321.0,24.0));
#4=IFCCARTESIANPOINT((0.1,0.2,0.3));
#11=IFCPOLYLOOP((#1,#2,#3));
#12=IFCPOLYLOOP((#4,#2,#3));
#21=IFCFACEOUTERBOUND(#11,.T.);
#22=IFCFACEOUTERBOUND(#12,.T.);
#31=IFCFACE((#21));
#32=IFCFACE((#22));
#40=IFCOPENSHELL((#31));
#41=IFCOPENSHELL((#32));
#50=IFCSHELLBASEDSURFACEMODEL((#40));
#51=IFCSHELLBASEDSURFACEMODEL((#41));
";
    let index = StepIndex::parse(ifc);

    assert!(geometry::item_uses_projected_coordinates(&index, 50));
    assert!(!geometry::item_uses_projected_coordinates(&index, 51));
}

#[test]
fn median_origin_ignores_far_away_feature_outliers() {
    let origin = median_origin(&[
        [292100.0, 2785200.0, 10.0],
        [292120.0, 2785220.0, 12.0],
        [292140.0, 2785240.0, 14.0],
        [2774943.0, 377989.0, -6.0],
        [1174018.0, -2542020.0, 17.0],
    ]);

    assert_eq!(origin.x, 292140.0);
    assert_eq!(origin.y, 2785200.0);
    assert_eq!(origin.z, 12.0);
}

#[test]
fn smooth_normals_average_same_batch_vertices_only() {
    let mut mesh = geometry::Mesh::new();
    mesh.positions = vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, 0.0],
    ];
    mesh.normals = vec![
        [0.0, 0.0, 1.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
    ];
    mesh.colors = vec![[1.0, 1.0, 1.0, 1.0]; mesh.positions.len()];
    mesh.batch_ids = vec![0, 0, 0, 0, 0, 0, 1];

    let smoothed = mesh.with_smoothed_normals_by_position(1e-6);
    let expected = 1.0 / 2.0_f64.sqrt();

    assert!((smoothed.normals[0][0] - expected).abs() < 1e-9);
    assert!((smoothed.normals[0][2] - expected).abs() < 1e-9);
    assert_eq!(smoothed.normals[0], smoothed.normals[3]);
    assert_eq!(smoothed.normals[6], [0.0, 1.0, 0.0]);
}

#[test]
fn smooth_normals_respect_angle_threshold() {
    let mut mesh = geometry::Mesh::new();
    mesh.positions = vec![[0.0, 0.0, 0.0], [0.0, 0.0, 0.0]];
    mesh.normals = vec![[0.0, 0.0, 1.0], [1.0, 0.0, 0.0]];
    mesh.colors = vec![[1.0, 1.0, 1.0, 1.0]; mesh.positions.len()];
    mesh.batch_ids = vec![0, 0];

    let sharp = mesh.with_smoothed_normals_by_position_angle(1e-6, 45.0);
    let full = mesh.with_smoothed_normals_by_position_angle(1e-6, 180.0);

    assert_eq!(sharp.normals[0], [0.0, 0.0, 1.0]);
    assert_eq!(sharp.normals[1], [1.0, 0.0, 0.0]);
    assert_ne!(full.normals[0], mesh.normals[0]);
    assert_eq!(full.normals[0], full.normals[1]);
}

#[test]
fn surface_aware_smoothing_preserves_cap_side_hard_edges() {
    let mut mesh = geometry::Mesh::new();
    mesh.positions = vec![
        [0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
    ];
    mesh.normals = vec![
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, 1.0],
    ];
    mesh.colors = vec![[1.0, 1.0, 1.0, 1.0]; mesh.positions.len()];
    mesh.batch_ids = vec![0; mesh.positions.len()];

    let smart = mesh.with_surface_aware_smoothed_normals(1e-6, 90.0);

    assert_eq!(smart.normals[0], [1.0, 0.0, 0.0]);
    assert_eq!(smart.normals[3], [0.0, 0.0, 1.0]);
}

#[test]
fn surface_aware_smoothing_blends_continuous_curved_faces() {
    let mut mesh = geometry::Mesh::new();
    mesh.positions = vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
    ];
    mesh.normals = vec![
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.9659258262890683, 0.25881904510252074, 0.0],
        [0.9659258262890683, 0.25881904510252074, 0.0],
        [0.9659258262890683, 0.25881904510252074, 0.0],
    ];
    mesh.colors = vec![[1.0, 1.0, 1.0, 1.0]; mesh.positions.len()];
    mesh.batch_ids = vec![0; mesh.positions.len()];

    let smart = mesh.with_surface_aware_smoothed_normals(1e-6, 90.0);

    assert!(smart.normals[0][0] > 0.99);
    assert!(smart.normals[0][1] > 0.12);
    assert_eq!(smart.normals[0], smart.normals[3]);
}

#[test]
fn circle_extrusion_segments_grow_with_radius_without_unbounded_tessellation() {
    assert_eq!(
        geometry::circle_extrusion_segments_for_radius(0.5, 0.025),
        24
    );
    assert_eq!(
        geometry::circle_extrusion_segments_for_radius(5.0, 0.025),
        48
    );
    assert_eq!(
        geometry::circle_extrusion_segments_for_radius(25.0, 0.025),
        64
    );
    assert_eq!(
        geometry::circle_extrusion_segments_for_radius(250.0, 0.025),
        64
    );
}

#[test]
fn revit_detection_finds_supported_install_roots() {
    let temp = tempfile::tempdir().expect("tempdir");
    let autodesk = temp.path().join("Autodesk");
    let revit_2026 = autodesk.join("Revit 2026");
    std::fs::create_dir_all(&revit_2026).expect("create fake revit dir");
    std::fs::write(revit_2026.join("Revit.exe"), b"").expect("fake revit exe");
    std::fs::create_dir_all(autodesk.join("Revit 2024")).expect("unsupported fake revit dir");
    std::fs::write(autodesk.join("Revit 2024").join("Revit.exe"), b"")
        .expect("fake unsupported revit exe");

    let installs = detect_revit_installations_in_roots([autodesk.as_path()]);

    assert_eq!(installs.len(), 1);
    assert_eq!(installs[0].version, RevitVersion::V2026);
    assert_eq!(installs[0].revit_exe, revit_2026.join("Revit.exe"));
}

#[test]
fn revit_detection_accepts_release_named_install_dirs() {
    let temp = tempfile::tempdir().expect("tempdir");
    let autodesk = temp.path().join("Autodesk");
    let revit_2027 = autodesk.join("Revit 2027 Release");
    let revit_2025 = autodesk.join("Autodesk Revit 2025");
    std::fs::create_dir_all(&revit_2027).expect("create fake revit dir");
    std::fs::create_dir_all(&revit_2025).expect("create fake revit dir");
    std::fs::write(revit_2027.join("Revit.exe"), b"").expect("fake revit exe");
    std::fs::write(revit_2025.join("Revit.exe"), b"").expect("fake revit exe");

    let installs = detect_revit_installations_in_roots([autodesk.as_path()]);

    assert_eq!(installs.len(), 2);
    assert_eq!(installs[0].version, RevitVersion::V2027);
    assert_eq!(installs[0].revit_exe, revit_2027.join("Revit.exe"));
    assert_eq!(installs[1].version, RevitVersion::V2025);
    assert_eq!(installs[1].revit_exe, revit_2025.join("Revit.exe"));
}

#[test]
fn explicit_revit_exe_parses_supported_version_from_path() {
    let temp = tempfile::tempdir().expect("tempdir");
    let install_dir = temp.path().join("Custom Autodesk").join("Revit 2026");
    std::fs::create_dir_all(&install_dir).expect("create fake revit dir");
    let revit_exe = install_dir.join("Revit.exe");
    std::fs::write(&revit_exe, b"").expect("fake revit exe");

    let install = revit_installation_from_exe(&revit_exe, None).expect("explicit install");

    assert_eq!(install.version, RevitVersion::V2026);
    assert_eq!(install.install_dir, install_dir);
    assert_eq!(install.revit_exe, revit_exe);
}

#[test]
fn missing_revit_message_points_to_official_downloads_and_manual_path() {
    let message = missing_revit_installation_message();

    assert!(message.contains("https://manage.autodesk.com/products"));
    assert!(message.contains("https://www.autodesk.com/products/revit/free-trial"));
    assert!(message.contains("--revit-exe"));
}

#[test]
fn revit_bridge_ifc_export_is_wrapped_in_transaction() {
    let source = include_str!("../revit_bridge/ExportApplication.cs");

    assert!(source.contains("new Transaction(document"));
    assert!(source.contains("transaction.Start()"));
    assert!(source.contains("transaction.Commit()"));
}

#[test]
fn rvt_export_job_serializes_expected_paths_and_ifc_options() {
    let job = RvtExportJob {
        input_rvt: "C:\\models\\damper.rvt".into(),
        output_ifc: "C:\\out\\damper.ifc".into(),
        result_json: "C:\\out\\damper.rvt-export-result.json".into(),
        options: RvtExportOptions::default(),
    };

    let value = serde_json::to_value(&job).expect("serialize job");

    assert_eq!(value["inputRvt"], "C:\\models\\damper.rvt");
    assert_eq!(value["outputIfc"], "C:\\out\\damper.ifc");
    assert_eq!(value["options"]["fileVersion"], "IFC2x3CV2");
    assert_eq!(value["options"]["exportInternalRevitPropertySets"], true);
    assert_eq!(value["options"]["exportBaseQuantities"], true);
    assert_eq!(value["options"]["exportMaterialPsets"], true);
}

#[test]
fn revit_like_ifc_wall_converts_to_flat_and_smooth_glb_with_metadata() {
    let temp = tempfile::tempdir().expect("tempdir");
    let input = temp.path().join("revit_wall.ifc");
    std::fs::write(&input, revit_like_ifc_wall()).expect("write ifc fixture");
    let output = temp.path().join("out");

    let outputs = ifc_to_3dtiles::convert_path(&ConvertOptions {
        input,
        output: output.clone(),
        source_epsg: 3826,
        tile_max_features: 100,
        tile_max_triangles: 1000,
        normal_mode: NormalMode::Both,
        smooth_angle_deg: 90.0,
        normal_overrides: None,
        skip_standalone_glbs: false,
        overwrite: true,
    })
    .expect("convert revit-like ifc");

    let out_dir = outputs.first().expect("output dir");
    assert!(out_dir.join("revit_wall_flat.glb").is_file());
    assert!(out_dir.join("revit_wall_smooth.glb").is_file());
    assert!(out_dir.join("metadata.json").is_file());
    assert!(out_dir.join("unsupported_geometry_report.json").is_file());
    assert!(out_dir.join("ifc_info.html").is_file());
    assert!(out_dir.join("ifc_info.json").is_file());
    assert!(out_dir.join("ifc_products.csv").is_file());
    assert!(out_dir.join("ifc_properties.csv").is_file());
    assert!(out_dir.join("ifc_geometry_items.csv").is_file());
    assert!(out_dir.join("mesh_diagnostic_report.json").is_file());
    assert!(out_dir.join("clean_edges").join("edges_90.json").is_file());
    assert!(out_dir.join("clean_edges.glb").is_file());
    assert!(out_dir.join("export_report.json").is_file());
    assert!(out_dir.join("tileset_smooth_90.json").is_file());
    assert!(
        out_dir
            .join("tiles_smooth_90")
            .join("tile_0000.b3dm")
            .is_file()
    );

    let flat_glb_json = read_glb_json(out_dir.join("revit_wall_flat.glb"));
    assert_eq!(
        flat_glb_json["nodes"][0]["extras"]["features"][0]["ifc_type"],
        "IFCWALL"
    );
    assert_eq!(
        flat_glb_json["nodes"][0]["extras"]["features"][0]["materials"],
        "預設新材料"
    );
    assert_eq!(flat_glb_json["meshes"][0]["extras"]["normalMode"], "flat");

    let metadata: serde_json::Value =
        serde_json::from_slice(&std::fs::read(out_dir.join("metadata.json")).expect("metadata"))
            .expect("metadata json");
    assert_eq!(metadata[0]["ifc_type"], "IFCWALL");
    assert_eq!(metadata[0]["name"], "Basic Wall");
    assert_eq!(metadata[0]["materials"], "預設新材料");
    assert_eq!(
        metadata[0]["material_names"],
        serde_json::json!(["預設新材料"])
    );
    assert_eq!(metadata[0]["psets"]["Pset_WallCommon"]["Reference"], "W1");

    let info_json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(out_dir.join("ifc_info.json")).expect("info json"))
            .expect("info json parse");
    assert_eq!(info_json["coordinate_info"]["source_epsg"], 3826);
    assert!(
        info_json["coordinate_info"]
            .get("epsg3826_bounds_min")
            .is_none()
    );
    assert!(info_json["coordinate_info"]["wgs84_origin"]["lon"].is_number());
    assert!(info_json["coordinate_info"]["wgs84_bounds_min"]["lat"].is_number());
    assert!(info_json["products"][0].get("epsg3826_center").is_none());
    assert!(info_json["products"][0]["wgs84_center"]["lon"].is_number());

    let info_html = std::fs::read_to_string(out_dir.join("ifc_info.html")).expect("info html");
    assert!(info_html.contains("Basic Wall"));
    assert!(info_html.contains("Pset_WallCommon"));
    assert!(info_html.contains("IFCFACETEDBREP"));
    assert!(info_html.contains("Coordinate Info"));
    assert!(info_html.contains("WGS84"));
    assert!(!info_html.contains("<td>EPSG:3826</td>"));
    assert!(info_html.contains("class=\"coord-line\"><span class=\"coord-axis\">lon</span>"));
    assert!(info_html.contains("class=\"coord-line\"><span class=\"coord-axis\">lat</span>"));
    assert!(info_html.contains("class=\"coord-line\"><span class=\"coord-axis\">h</span>"));
    assert!(info_html.contains("id=\"miniMap\""));
    assert!(info_html.contains("https://www.focusit.com.tw/easymap/easymap/easymap.js"));
    assert!(info_html.contains("new Easymap(\"miniMap\")"));
    assert!(info_html.contains("new dgWKT"));
    assert!(info_html.contains("<nav class=\"tabs\" role=\"tablist\">"));
    assert!(info_html.contains("data-tab-target=\"overviewTab\""));
    assert!(info_html.contains("data-tab-target=\"productsTab\""));
    assert!(info_html.contains("data-tab-target=\"propertiesTab\""));
    assert!(info_html.contains("data-tab-target=\"geometryTab\""));
    assert!(info_html.contains("data-tab-target=\"entitiesTab\""));
    assert!(info_html.contains("id=\"overviewTab\" class=\"tab-panel active\""));
    assert!(info_html.contains("id=\"propertiesTab\" class=\"tab-panel\""));
    assert!(info_html.contains("data-property-step=\"90\""));
    assert!(info_html.contains("switchTab(\"propertiesTab\", true)"));
    assert!(info_html.contains("function switchTab(panelId, keepSearch = false)"));
    assert!(info_html.contains("searchInput.value = \"\";"));
    assert!(info_html.contains("filterActivePanel()"));
    assert!(info_html.contains("id=\"columnControls\""));
    assert!(info_html.contains("data-column-toggle"));
    assert!(info_html.contains("renderColumnControls()"));
    assert!(info_html.contains("toggleColumn("));

    let products_csv =
        std::fs::read_to_string(out_dir.join("ifc_products.csv")).expect("products csv");
    assert!(products_csv.contains("ifc_step_id,global_id,ifc_type"));
    assert!(!products_csv.contains("epsg3826_min_x"));
    assert!(products_csv.contains("wgs84_center_lon,wgs84_center_lat,wgs84_center_height"));
    assert!(products_csv.contains("90,WALLGUID,IFCWALL"));
    assert!(products_csv.contains(",true,12"));

    let properties_csv =
        std::fs::read_to_string(out_dir.join("ifc_properties.csv")).expect("properties csv");
    assert!(properties_csv.contains("90,WALLGUID,IFCWALL"));
    assert!(properties_csv.contains("Pset_WallCommon,Reference,W1"));
    assert!(properties_csv.contains("Pset_WallCommon,DangerousFormula,'=2+2"));

    let geometry_csv =
        std::fs::read_to_string(out_dir.join("ifc_geometry_items.csv")).expect("geometry csv");
    assert!(geometry_csv.contains("90,WALLGUID,IFCWALL"));
    assert!(geometry_csv.contains("Body,Brep,61,IFCFACETEDBREP"));

    let mesh_report: serde_json::Value = serde_json::from_slice(
        &std::fs::read(out_dir.join("mesh_diagnostic_report.json")).expect("mesh report"),
    )
    .expect("mesh report json");
    assert_eq!(mesh_report["crease_angle_degrees"], 30.0);
    assert_eq!(mesh_report["min_edge_length"], 0.01);
    assert_eq!(mesh_report["products"][0]["ifc_step_id"], 90);
    assert_eq!(mesh_report["products"][0]["representation_type"], "Brep");
    assert_eq!(mesh_report["products"][0]["triangle_count"], 12);
    assert_eq!(mesh_report["products"][0]["candidate_edge_count"], 18);
    assert_eq!(mesh_report["products"][0]["unique_edge_count"], 18);
    assert_eq!(mesh_report["products"][0]["crease_edge_count"], 12);
    assert_eq!(mesh_report["products"][0]["coplanar_shared_edge_count"], 6);
    assert_eq!(mesh_report["products"][0]["removed_short_edge_count"], 0);
    assert_eq!(mesh_report["products"][0]["material_color_count"], 1);
    assert_eq!(
        mesh_report["top_triangle_heavy_products"][0]["ifc_step_id"],
        90
    );

    let clean_edges: serde_json::Value = serde_json::from_slice(
        &std::fs::read(out_dir.join("clean_edges").join("edges_90.json"))
            .expect("clean edge metadata"),
    )
    .expect("clean edge json");
    assert_eq!(clean_edges["coordinate_space"], "tileset-local");
    assert_eq!(clean_edges["min_edge_length"], 0.01);
    assert_eq!(clean_edges["edge_count"], 12);
    assert_eq!(clean_edges["edges"].as_array().expect("edges").len(), 12);

    let clean_edges_glb_json = read_glb_json(out_dir.join("clean_edges.glb"));
    assert_eq!(
        clean_edges_glb_json["meshes"][0]["primitives"][0]["mode"],
        1
    );
    assert_eq!(clean_edges_glb_json["accessors"][0]["count"], 24);
    assert_eq!(
        clean_edges_glb_json["materials"][0]["pbrMetallicRoughness"]["baseColorFactor"],
        serde_json::json!([0.0, 0.0, 0.0, 0.65])
    );

    let export_report: serde_json::Value = serde_json::from_slice(
        &std::fs::read(out_dir.join("export_report.json")).expect("export report"),
    )
    .expect("export report json");
    let clean_overlay = &export_report["clean_edge_overlay"];
    assert_eq!(clean_overlay["file"], "clean_edges.glb");
    assert_eq!(clean_overlay["color"], "#000000");
    assert_eq!(clean_overlay["opacity"], 0.65);
    assert_eq!(clean_overlay["width_px"], 1);
    assert_eq!(clean_overlay["source_triangle_count"], 12);
    assert_eq!(clean_overlay["candidate_edge_count"], 18);
    assert_eq!(clean_overlay["kept_boundary_edge_count"], 0);
    assert_eq!(clean_overlay["kept_crease_edge_count"], 12);
    assert_eq!(clean_overlay["removed_coplanar_edge_count"], 6);
    assert_eq!(clean_overlay["removed_short_edge_count"], 0);

    let smooth_90_tileset: serde_json::Value = serde_json::from_slice(
        &std::fs::read(out_dir.join("tileset_smooth_90.json")).expect("smooth 90 tileset"),
    )
    .expect("smooth 90 tileset json");
    assert_eq!(
        smooth_90_tileset["root"]["children"][0]["content"]["uri"],
        "tiles_smooth_90/tile_0000.b3dm"
    );
}

#[test]
fn swept_solid_circle_proxy_converts_to_glb_with_metadata() {
    let temp = tempfile::tempdir().expect("tempdir");
    let input = temp.path().join("revit_cable.ifc");
    std::fs::write(&input, revit_like_ifc_cable_swept_solid()).expect("write ifc fixture");
    let output = temp.path().join("out");

    let outputs = ifc_to_3dtiles::convert_path(&ConvertOptions {
        input,
        output: output.clone(),
        source_epsg: 3826,
        tile_max_features: 100,
        tile_max_triangles: 1000,
        normal_mode: NormalMode::Both,
        smooth_angle_deg: 90.0,
        normal_overrides: None,
        skip_standalone_glbs: false,
        overwrite: true,
    })
    .expect("convert swept solid cable");

    let out_dir = outputs.first().expect("output dir");
    let flat_glb_json = read_glb_json(out_dir.join("revit_cable_flat.glb"));
    assert_eq!(flat_glb_json["accessors"][0]["count"], 288);
    assert!(out_dir.join("revit_cable_smooth.glb").is_file());
    assert!(out_dir.join("revit_cable_smooth_full.glb").is_file());
    assert!(
        out_dir
            .join("tiles_smooth")
            .join("tile_0000.b3dm")
            .is_file()
    );
    assert!(
        out_dir
            .join("tiles_smooth_90")
            .join("tile_0000.b3dm")
            .is_file()
    );
    assert_ne!(
        std::fs::read(out_dir.join("tiles_smooth").join("tile_0000.b3dm"))
            .expect("full smooth tile"),
        std::fs::read(out_dir.join("tiles_smooth_90").join("tile_0000.b3dm"))
            .expect("smart smooth tile")
    );
    assert_eq!(
        flat_glb_json["nodes"][0]["extras"]["features"][0]["ifc_type"],
        "IFCBUILDINGELEMENTPROXY"
    );

    let metadata: serde_json::Value =
        serde_json::from_slice(&std::fs::read(out_dir.join("metadata.json")).expect("metadata"))
            .expect("metadata json");
    assert_eq!(metadata[0]["name"], "P44橋柱預力鋼纜");
}

#[test]
fn normal_overrides_write_hybrid_outputs_and_auditable_match_statuses() {
    let temp = tempfile::tempdir().expect("tempdir");
    let input = temp.path().join("revit_cable.ifc");
    std::fs::write(&input, revit_like_ifc_cable_swept_solid()).expect("write ifc fixture");
    let normal_overrides = temp.path().join("normal-overrides.json");
    std::fs::write(
        &normal_overrides,
        r#"{
          "schema_version": 1,
          "default_profile": "flat",
          "overrides": [
            {"global_id": "CABLEGUID", "profile": "full_smooth"},
            {"global_id": "MISSINGGUID", "profile": "full_smooth"}
          ]
        }"#,
    )
    .expect("write normal overrides");
    let output = temp.path().join("out");

    let outputs = ifc_to_3dtiles::convert_path(&ConvertOptions {
        input,
        output,
        source_epsg: 3826,
        tile_max_features: 100,
        tile_max_triangles: 1000,
        normal_mode: NormalMode::Both,
        smooth_angle_deg: 90.0,
        normal_overrides: Some(normal_overrides),
        skip_standalone_glbs: false,
        overwrite: true,
    })
    .expect("convert with hybrid normal overrides");

    let out_dir = outputs.first().expect("output dir");
    assert!(out_dir.join("revit_cable_hybrid.glb").is_file());
    assert!(
        out_dir
            .join("tiles_hybrid")
            .join("tile_0000.b3dm")
            .is_file()
    );
    assert!(out_dir.join("tileset_hybrid.json").is_file());
    assert_ne!(
        std::fs::read(out_dir.join("tiles").join("tile_0000.b3dm")).expect("flat tile"),
        std::fs::read(out_dir.join("tiles_hybrid").join("tile_0000.b3dm")).expect("hybrid tile")
    );
    let report: serde_json::Value = serde_json::from_slice(
        &std::fs::read(out_dir.join("normal_override_match_report.json"))
            .expect("normal override match report"),
    )
    .expect("normal override match report json");
    assert_eq!(report["summary"]["matched"], 1);
    assert_eq!(report["summary"]["missing"], 1);
}

#[test]
fn conversion_without_normal_overrides_keeps_legacy_outputs_only() {
    let temp = tempfile::tempdir().expect("tempdir");
    let input = temp.path().join("revit_cable.ifc");
    std::fs::write(&input, revit_like_ifc_cable_swept_solid()).expect("write ifc fixture");
    let output = temp.path().join("out");

    let outputs = ifc_to_3dtiles::convert_path(&ConvertOptions {
        input,
        output,
        source_epsg: 3826,
        tile_max_features: 100,
        tile_max_triangles: 1000,
        normal_mode: NormalMode::Both,
        smooth_angle_deg: 90.0,
        normal_overrides: None,
        skip_standalone_glbs: false,
        overwrite: true,
    })
    .expect("convert without hybrid normal overrides");

    let out_dir = outputs.first().expect("output dir");
    assert!(out_dir.join("revit_cable_flat.glb").is_file());
    assert!(out_dir.join("revit_cable_smooth.glb").is_file());
    assert!(!out_dir.join("revit_cable_hybrid.glb").exists());
    assert!(!out_dir.join("tiles_hybrid").exists());
    assert!(!out_dir.join("tileset_hybrid.json").exists());
    assert!(!out_dir.join("normal_override_match_report.json").exists());
}

#[test]
fn conversion_can_skip_standalone_glbs_and_still_write_3d_tiles() {
    let temp = tempfile::tempdir().expect("tempdir");
    let input = temp.path().join("revit_cable.ifc");
    std::fs::write(&input, revit_like_ifc_cable_swept_solid()).expect("write ifc fixture");
    let output = temp.path().join("out");

    let outputs = ifc_to_3dtiles::convert_path(&ConvertOptions {
        input,
        output,
        source_epsg: 3826,
        tile_max_features: 100,
        tile_max_triangles: 1000,
        normal_mode: NormalMode::Both,
        smooth_angle_deg: 90.0,
        normal_overrides: None,
        skip_standalone_glbs: true,
        overwrite: true,
    })
    .expect("convert tiles without standalone GLBs");

    let out_dir = outputs.first().expect("output dir");
    assert!(out_dir.join("tileset.json").is_file());
    assert!(out_dir.join("tiles").join("tile_0000.b3dm").is_file());
    assert!(out_dir.join("metadata.json").is_file());
    assert!(!out_dir.join("revit_cable_flat.glb").exists());
    assert!(!out_dir.join("revit_cable_smooth.glb").exists());
    assert!(!out_dir.join("revit_cable_smooth_full.glb").exists());
}

#[test]
fn unsupported_report_includes_skipped_empty_products() {
    let temp = tempfile::tempdir().expect("tempdir");
    let input = temp.path().join("unsupported_swept.ifc");
    std::fs::write(&input, revit_like_ifc_wall_with_unsupported_swept_solid())
        .expect("write ifc fixture");
    let output = temp.path().join("out");

    let outputs = ifc_to_3dtiles::convert_path(&ConvertOptions {
        input,
        output: output.clone(),
        source_epsg: 3826,
        tile_max_features: 100,
        tile_max_triangles: 1000,
        normal_mode: NormalMode::Both,
        smooth_angle_deg: 90.0,
        normal_overrides: None,
        skip_standalone_glbs: false,
        overwrite: true,
    })
    .expect("convert fixture with unsupported swept solid");

    let out_dir = outputs.first().expect("output dir");
    let report: serde_json::Value = serde_json::from_slice(
        &std::fs::read(out_dir.join("unsupported_geometry_report.json"))
            .expect("unsupported report"),
    )
    .expect("unsupported report json");
    assert_eq!(report["unsupported_items"]["IFCEXTRUDEDAREASOLID"], 1);
}

#[test]
fn ifc_info_subcommand_core_exports_html_and_csv_without_converting_tiles() {
    let temp = tempfile::tempdir().expect("tempdir");
    let input = temp.path().join("revit_wall.ifc");
    std::fs::write(&input, revit_like_ifc_wall()).expect("write ifc fixture");
    let output = temp.path().join("ifc_info");

    let outputs =
        ifc_to_3dtiles::ifc_info::write_ifc_info_path(&input, &output).expect("write ifc info");

    assert_eq!(outputs, vec![output.clone()]);
    assert!(output.join("ifc_info.html").is_file());
    assert!(output.join("ifc_products.csv").is_file());
    assert!(output.join("ifc_properties.csv").is_file());
    assert!(output.join("ifc_geometry_items.csv").is_file());
    assert!(!output.join("tileset.json").exists());

    let products_csv =
        std::fs::read_to_string(output.join("ifc_products.csv")).expect("products csv");
    assert!(products_csv.contains("90,WALLGUID,IFCWALL"));
    assert!(products_csv.contains("wgs84_min_lon,wgs84_min_lat,wgs84_min_height"));
    assert!(!products_csv.contains("epsg3826_min_x"));
    assert!(products_csv.contains(",false,0"));
    assert!(products_csv.contains(",false,0,2,1,,,,,,,,,"));
}

#[test]
fn single_large_feature_is_split_across_multiple_b3dm_tiles() {
    let temp = tempfile::tempdir().expect("tempdir");
    let input = temp.path().join("revit_wall.ifc");
    std::fs::write(&input, revit_like_ifc_wall()).expect("write ifc fixture");
    let output = temp.path().join("out");

    let outputs = ifc_to_3dtiles::convert_path(&ConvertOptions {
        input,
        output: output.clone(),
        source_epsg: 3826,
        tile_max_features: 100,
        tile_max_triangles: 4,
        normal_mode: NormalMode::Both,
        smooth_angle_deg: 90.0,
        normal_overrides: None,
        skip_standalone_glbs: false,
        overwrite: true,
    })
    .expect("convert split fixture");

    let out_dir = outputs.first().expect("output dir");
    let tile_count = std::fs::read_dir(out_dir.join("tiles"))
        .expect("tiles dir")
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "b3dm"))
        .count();
    let smooth_tile_count = std::fs::read_dir(out_dir.join("tiles_smooth"))
        .expect("smooth tiles dir")
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "b3dm"))
        .count();

    assert_eq!(tile_count, 3);
    assert_eq!(smooth_tile_count, 3);
    assert!(out_dir.join("tiles").join("tile_0002.b3dm").is_file());
    assert!(
        out_dir
            .join("tiles_smooth")
            .join("tile_0002.b3dm")
            .is_file()
    );
}

fn read_glb_json(path: impl AsRef<Path>) -> serde_json::Value {
    let bytes = std::fs::read(path).expect("read glb");
    assert_eq!(&bytes[0..4], b"glTF");
    let json_length = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    assert_eq!(&bytes[16..20], b"JSON");
    serde_json::from_slice(&bytes[20..20 + json_length]).expect("glb json")
}

fn push_test_triangle(mesh: &mut Mesh, a: [f64; 3], b: [f64; 3], c: [f64; 3], item_id: u32) {
    push_colored_test_triangle(mesh, a, b, c, item_id, [0.5, 0.5, 0.5, 1.0]);
}

fn push_colored_test_triangle(
    mesh: &mut Mesh,
    a: [f64; 3],
    b: [f64; 3],
    c: [f64; 3],
    item_id: u32,
    color: [f32; 4],
) {
    let normal = {
        let ab = geometry::Vec3::new(b[0] - a[0], b[1] - a[1], b[2] - a[2]);
        let ac = geometry::Vec3::new(c[0] - a[0], c[1] - a[1], c[2] - a[2]);
        ab.cross(ac).normalized().to_array()
    };
    for point in [a, b, c] {
        mesh.positions.push(point);
        mesh.normals.push(normal);
        mesh.colors.push(color);
        mesh.batch_ids.push(0);
        mesh.item_ids.push(item_id);
        mesh.bounds
            .include(geometry::Vec3::new(point[0], point[1], point[2]));
    }
}

fn minimal_glb_with_bounds(bounds: &[[f64; 3]; 2]) -> Vec<u8> {
    let json = serde_json::json!({
        "asset": { "version": "2.0" },
        "scenes": [{ "nodes": [0] }],
        "scene": 0,
        "nodes": [{ "mesh": 0 }],
        "meshes": [{
            "primitives": [{
                "attributes": { "POSITION": 0 },
                "mode": 4
            }]
        }],
        "accessors": [{
            "componentType": 5126,
            "count": 3,
            "type": "VEC3",
            "min": bounds[0],
            "max": bounds[1]
        }]
    });
    let mut json_bytes = serde_json::to_vec(&json).expect("json");
    while !json_bytes.len().is_multiple_of(4) {
        json_bytes.push(b' ');
    }
    let total_len = 12 + 8 + json_bytes.len();
    let mut glb = Vec::with_capacity(total_len);
    glb.extend_from_slice(b"glTF");
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&(total_len as u32).to_le_bytes());
    glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    glb.extend_from_slice(b"JSON");
    glb.extend_from_slice(&json_bytes);
    glb
}

fn minimal_translated_glb(bounds: &[[f64; 3]; 2], translation: [f64; 3]) -> Vec<u8> {
    let json = serde_json::json!({
        "asset": { "version": "2.0" },
        "scenes": [{ "nodes": [0] }],
        "scene": 0,
        "nodes": [{ "mesh": 0, "translation": translation }],
        "meshes": [{
            "primitives": [{
                "attributes": { "POSITION": 0 },
                "mode": 4
            }]
        }],
        "accessors": [{
            "componentType": 5126,
            "count": 3,
            "type": "VEC3",
            "min": bounds[0],
            "max": bounds[1]
        }]
    });
    let mut json_bytes = serde_json::to_vec(&json).expect("json");
    while !json_bytes.len().is_multiple_of(4) {
        json_bytes.push(b' ');
    }
    let total_len = 12 + 8 + json_bytes.len();
    let mut glb = Vec::with_capacity(total_len);
    glb.extend_from_slice(b"glTF");
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&(total_len as u32).to_le_bytes());
    glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    glb.extend_from_slice(b"JSON");
    glb.extend_from_slice(&json_bytes);
    glb
}

fn minimal_split_glb() -> Vec<u8> {
    let mut bin = Vec::new();
    let mut buffer_views = Vec::new();
    let mut accessors = Vec::new();
    let bounds = [
        [[0.0, 0.0, 0.0], [1.0, 1.0, 0.0]],
        [[2.0, 0.0, 0.0], [3.0, 1.0, 0.0]],
    ];
    for (index, bound) in bounds.iter().enumerate() {
        let offset = bin.len();
        for point in [
            [bound[0][0], bound[0][1], bound[0][2]],
            [bound[1][0], bound[0][1], bound[0][2]],
            [bound[0][0], bound[1][1], bound[0][2]],
        ] {
            for value in point {
                bin.extend_from_slice(&(value as f32).to_le_bytes());
            }
        }
        buffer_views.push(serde_json::json!({
            "buffer": 0,
            "byteOffset": offset,
            "byteLength": bin.len() - offset,
            "target": 34962
        }));
        accessors.push(serde_json::json!({
            "bufferView": index,
            "componentType": 5126,
            "count": 3,
            "type": "VEC3",
            "min": bound[0],
            "max": bound[1]
        }));
    }
    let json = serde_json::json!({
        "asset": { "version": "2.0" },
        "buffers": [{ "byteLength": bin.len() }],
        "bufferViews": buffer_views,
        "accessors": accessors,
        "scenes": [{ "nodes": [0] }],
        "scene": 0,
        "nodes": [{ "mesh": 0 }],
        "meshes": [{
            "primitives": [
                { "attributes": { "POSITION": 0 }, "mode": 4 },
                { "attributes": { "POSITION": 1 }, "mode": 4 }
            ]
        }]
    });
    build_glb(json, bin)
}

fn minimal_indexed_split_glb() -> Vec<u8> {
    let mut bin = Vec::new();
    let positions_offset = bin.len();
    for point in [
        [0.0f32, 0.0, 0.0],
        [1.0f32, 0.0, 0.0],
        [0.0f32, 1.0, 0.0],
        [1.0f32, 1.0, 0.0],
    ] {
        for value in point {
            bin.extend_from_slice(&value.to_le_bytes());
        }
    }
    let indices_offset = bin.len();
    for index in [0u16, 1, 2, 1, 3, 2] {
        bin.extend_from_slice(&index.to_le_bytes());
    }
    let json = serde_json::json!({
        "asset": { "version": "2.0" },
        "buffers": [{ "byteLength": bin.len() }],
        "bufferViews": [
            {
                "buffer": 0,
                "byteOffset": positions_offset,
                "byteLength": indices_offset - positions_offset,
                "target": 34962
            },
            {
                "buffer": 0,
                "byteOffset": indices_offset,
                "byteLength": bin.len() - indices_offset,
                "target": 34963
            }
        ],
        "accessors": [
            {
                "bufferView": 0,
                "componentType": 5126,
                "count": 4,
                "type": "VEC3",
                "min": [0.0, 0.0, 0.0],
                "max": [1.0, 1.0, 0.0]
            },
            {
                "bufferView": 1,
                "componentType": 5123,
                "count": 6,
                "type": "SCALAR"
            }
        ],
        "scenes": [{ "nodes": [0] }],
        "scene": 0,
        "nodes": [{ "mesh": 0 }],
        "meshes": [{
            "primitives": [{
                "attributes": { "POSITION": 0 },
                "indices": 1,
                "mode": 4
            }]
        }]
    });
    build_glb(json, bin)
}

fn build_glb(json: serde_json::Value, mut bin: Vec<u8>) -> Vec<u8> {
    let mut json_bytes = serde_json::to_vec(&json).expect("json");
    while !json_bytes.len().is_multiple_of(4) {
        json_bytes.push(b' ');
    }
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let total_len = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut glb = Vec::with_capacity(total_len);
    glb.extend_from_slice(b"glTF");
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&(total_len as u32).to_le_bytes());
    glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    glb.extend_from_slice(b"JSON");
    glb.extend_from_slice(&json_bytes);
    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(b"BIN\0");
    glb.extend_from_slice(&bin);
    glb
}

fn revit_like_ifc_wall() -> &'static str {
    "\
ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('ViewDefinition [CoordinationView_V2.0]'),'2;1');
FILE_SCHEMA(('IFC2X3'));
ENDSEC;
DATA;
#1=IFCPROJECT('P1',$,'Project',$,$,$,$,$);
#2=IFCSITE('S1',$,'Site',$,$,$,$,$,$,$,$,$,$,$);
#3=IFCBUILDING('B1',$,'Building',$,$,$,$,$,$,$,$,$);
#4=IFCBUILDINGSTOREY('ST1',$,'Level 1',$,$,$,$,$,$);
#5=IFCRELAGGREGATES('RA1',$,$,$,#1,(#2));
#6=IFCRELAGGREGATES('RA2',$,$,$,#2,(#3));
#7=IFCRELAGGREGATES('RA3',$,$,$,#3,(#4));
#10=IFCCARTESIANPOINT((0.,0.,0.));
#11=IFCDIRECTION((0.,0.,1.));
#12=IFCDIRECTION((1.,0.,0.));
#13=IFCAXIS2PLACEMENT3D(#10,#11,#12);
#14=IFCLOCALPLACEMENT($,#13);
#20=IFCCARTESIANPOINT((0.,0.,0.));
#21=IFCCARTESIANPOINT((1.,0.,0.));
#22=IFCCARTESIANPOINT((1.,1.,0.));
#23=IFCCARTESIANPOINT((0.,1.,0.));
#24=IFCCARTESIANPOINT((0.,0.,1.));
#25=IFCCARTESIANPOINT((1.,0.,1.));
#26=IFCCARTESIANPOINT((1.,1.,1.));
#27=IFCCARTESIANPOINT((0.,1.,1.));
#30=IFCPOLYLOOP((#20,#21,#22,#23));
#31=IFCPOLYLOOP((#24,#27,#26,#25));
#32=IFCPOLYLOOP((#20,#24,#25,#21));
#33=IFCPOLYLOOP((#21,#25,#26,#22));
#34=IFCPOLYLOOP((#22,#26,#27,#23));
#35=IFCPOLYLOOP((#23,#27,#24,#20));
#40=IFCFACEOUTERBOUND(#30,.T.);
#41=IFCFACEOUTERBOUND(#31,.T.);
#42=IFCFACEOUTERBOUND(#32,.T.);
#43=IFCFACEOUTERBOUND(#33,.T.);
#44=IFCFACEOUTERBOUND(#34,.T.);
#45=IFCFACEOUTERBOUND(#35,.T.);
#50=IFCFACE((#40));
#51=IFCFACE((#41));
#52=IFCFACE((#42));
#53=IFCFACE((#43));
#54=IFCFACE((#44));
#55=IFCFACE((#45));
#60=IFCCLOSEDSHELL((#50,#51,#52,#53,#54,#55));
#61=IFCFACETEDBREP(#60);
#70=IFCCOLOURRGB($,0.1,0.2,0.3);
#71=IFCSURFACESTYLESHADING(#70);
#72=IFCSURFACESTYLE($,.BOTH.,(#71));
#73=IFCPRESENTATIONSTYLEASSIGNMENT((#72));
#74=IFCSTYLEDITEM(#61,(#73),$);
#80=IFCSHAPEREPRESENTATION($,'Body','Brep',(#61));
#81=IFCPRODUCTDEFINITIONSHAPE($,$,(#80));
#90=IFCWALL('WALLGUID',$,'Basic Wall','Wall from Revit',$,#14,#81,'W1');
#91=IFCRELCONTAINEDINSPATIALSTRUCTURE('RC1',$,$,$,(#90),#4);
#92=IFCMATERIAL('\\X2\\98108A2D65B067506599\\X0\\');
#93=IFCRELASSOCIATESMATERIAL('RM1',$,$,$,(#90),#92);
#100=IFCPROPERTYSINGLEVALUE('Reference',$,IFCLABEL('W1'),$);
#103=IFCPROPERTYSINGLEVALUE('DangerousFormula',$,IFCLABEL('=2+2'),$);
#101=IFCPROPERTYSET('PS1',$,'Pset_WallCommon',$,(#100,#103));
#102=IFCRELDEFINESBYPROPERTIES('RD1',$,$,$,(#90),#101);
ENDSEC;
END-ISO-10303-21;
"
}

fn revit_like_ifc_cable_swept_solid() -> &'static str {
    "\
ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('ViewDefinition [CoordinationView_V2.0]'),'2;1');
FILE_SCHEMA(('IFC2X3'));
ENDSEC;
DATA;
#1=IFCPROJECT('P1',$,'Project',$,$,$,$,$);
#10=IFCCARTESIANPOINT((0.,0.,0.));
#11=IFCDIRECTION((0.,0.,1.));
#12=IFCDIRECTION((1.,0.,0.));
#13=IFCAXIS2PLACEMENT3D(#10,#11,#12);
#14=IFCLOCALPLACEMENT($,#13);
#20=IFCCARTESIANPOINT((0.,0.));
#21=IFCDIRECTION((1.,0.));
#22=IFCAXIS2PLACEMENT2D(#20,#21);
#23=IFCCIRCLEPROFILEDEF(.AREA.,'Cable',#22,0.5);
#24=IFCEXTRUDEDAREASOLID(#23,#13,#11,10.);
#25=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#24));
#26=IFCPRODUCTDEFINITIONSHAPE($,$,(#25));
#27=IFCBUILDINGELEMENTPROXY('CABLEGUID',$,'P44\\X2\\6A4B67F19810529B92FC7E9C\\X0\\',$,$,#14,#26,'C1',$);
ENDSEC;
END-ISO-10303-21;
"
}

fn revit_like_ifc_wall_with_unsupported_swept_solid() -> String {
    revit_like_ifc_wall().replace(
        "ENDSEC;\nEND-ISO-10303-21;",
        "\
#200=IFCCARTESIANPOINT((0.,0.));
#201=IFCCARTESIANPOINT((1.,0.));
#202=IFCCARTESIANPOINT((0.,1.));
#203=IFCPOLYLINE((#200,#201,#202,#200));
#204=IFCRECTANGLEPROFILEDEF(.AREA.,'Unsupported rectangle',$,1.,1.);
#205=IFCEXTRUDEDAREASOLID(#204,#13,#11,1.);
#206=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#205));
#207=IFCPRODUCTDEFINITIONSHAPE($,$,(#206));
#208=IFCBUILDINGELEMENTPROXY('UNSUPPORTEDGUID',$,'Unsupported swept',$,$,#14,#207,'U1',$);
ENDSEC;
END-ISO-10303-21;",
    )
}
