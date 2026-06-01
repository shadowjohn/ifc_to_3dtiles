use ifc_to_3dtiles::{
    cad_conversion::{
        CadConversionReportEntry, CadConversionStatus, NormalizedCadInspectReportEntry,
    },
    cad_entity_inspect::{
        CadEntity, CadEntityStats, entity_fingerprint_hash, parse_ogrinfo_entities,
        scan_wkt_coordinates, summarize_entities, write_entity_inspect_db,
    },
    cad_metadata::{CadHierarchyDump, CadLevel, CadMaterial, CadModel, CadReference},
    fingerprint::{GeometryFingerprint, duplicate_candidate_score},
    geometry_preview::{
        GeometryPreviewBuildOptions, GeometryPreviewFeature, PreviewLineWidthMode,
        PreviewMaterialMode, SemanticRulesConfig, build_geometry_diagnostic_report,
        build_geometry_diagnostic_report_with_semantic_rules, build_geometry_preview_tileset_json,
        build_geometry_transform_diff_report, build_hybrid_geometry_preview_with_semantic_rules,
        build_minimal_geometry_preview, build_minimal_geometry_preview_with_semantic_rules,
    },
    georef::{
        Aoi, Bounds2, BoundsSummary, SourceTransform, classify_source_scale, decide_source_status,
    },
    inspect::{CadProbeSummary, read_cad_probe_summary},
    inspect::{discover_sources, source_format_from_path, write_empty_cad_metadata_dumps},
    inspect_drilldown::{
        ApprovalSourceDecision, CountDiff, DuplicatePairCompare, EntityBboxRecord, EntityOutlier,
        EntityOutlierReport, classify_approval_manifests, compare_duplicate_pair,
        detect_entity_outliers, render_phase1e_html_section,
    },
    inspect_review::{
        InspectDuplicateCandidate, InspectReviewReport, InspectReviewSource,
        build_review_report_from_db, duplicate_review_score, render_review_html,
    },
    project::{ProjectManifest, SourceFormat, SourceRecord, SourceStatus, WorkspaceLayout},
    publish_skeleton::{
        build_publish_skeleton, render_publish_viewer_html, render_publish_viewer_html_with_data,
        render_publish_viewer_html_with_data_and_spatial,
    },
    runtime_geometry::{RuntimeFeatureGeometry, build_runtime_proxy_glb},
    runtime_metadata::{
        RUNTIME_METADATA_FIELDS, RuntimeFeatureMetadata, RuntimeMetadataPayload,
        validate_runtime_metadata_fields,
    },
    runtime_publish::{
        RuntimeSourceBuildSummary, build_runtime_budget_report,
        build_runtime_budget_report_with_pick_index, build_runtime_manifest,
    },
    spatial_pick::{
        SpatialPickFeatureInput, SpatialPickMetadataRef, SpatialPickSourceInput,
        build_spatial_pick_index,
    },
    spatial_qa::{SpatialQaAoi, build_spatial_qa_manifest, render_spatial_qa_review_summary},
};
use std::{collections::BTreeMap, fs, path::PathBuf};

#[test]
fn workspace_layout_uses_predictable_folders() {
    let layout = WorkspaceLayout::new(PathBuf::from(r"C:\work\tamkang_bridge"));

    assert_eq!(
        layout.sources,
        PathBuf::from(r"C:\work\tamkang_bridge\sources")
    );
    assert_eq!(
        layout.staging,
        PathBuf::from(r"C:\work\tamkang_bridge\staging")
    );
    assert_eq!(
        layout.normalized,
        PathBuf::from(r"C:\work\tamkang_bridge\normalized")
    );
    assert_eq!(
        layout.publish,
        PathBuf::from(r"C:\work\tamkang_bridge\publish")
    );
}

#[test]
fn source_record_preserves_source_identity() {
    let source = SourceRecord {
        id: "dgn-djb-m-su-monitor".to_string(),
        display_name: "DJB-M-SU-監測.dgn.i".to_string(),
        original_file_name: "DJB-M-SU-監測.dgn.i.dgn".to_string(),
        relative_path: PathBuf::from(r"sources\DJB-M-SU-監測.dgn.i.dgn"),
        path: PathBuf::from(r"sources\DJB-M-SU-監測.dgn.i.dgn"),
        format: SourceFormat::Dgn,
        status: SourceStatus::PendingInspect,
        original_size_bytes: 170_884_000,
        detected_crs: None,
        unit_scale_to_meter: None,
        anchor_distance_m: None,
        raw_bbox: None,
        percentile_bbox: None,
        transform: None,
        cad_metadata_path: None,
        fingerprint_hash: None,
        duplicate_candidates: vec![],
        inspect_status: None,
        selected_scale: None,
        warnings: vec![],
    };

    assert_eq!(source.format, SourceFormat::Dgn);
    assert_eq!(source.status, SourceStatus::PendingInspect);
    assert_eq!(source.display_name, "DJB-M-SU-監測.dgn.i");
    assert_eq!(source.original_file_name, "DJB-M-SU-監測.dgn.i.dgn");
}

#[test]
fn project_manifest_serializes_to_stable_json() {
    let manifest = ProjectManifest {
        project_id: "tamkang_bridge".to_string(),
        source_epsg: 3826,
        anchor_source_id: None,
        allowed_scales: vec![1000.0, 1.0, 0.1, 0.01, 0.001],
        sources: vec![SourceRecord {
            id: "dgn-djb-m-su-monitor".to_string(),
            display_name: "DJB-M-SU-監測.dgn.i".to_string(),
            original_file_name: "DJB-M-SU-監測.dgn.i.dgn".to_string(),
            relative_path: PathBuf::from(r"sources\DJB-M-SU-監測.dgn.i.dgn"),
            path: PathBuf::from(r"sources\DJB-M-SU-監測.dgn.i.dgn"),
            format: SourceFormat::Dgn,
            status: SourceStatus::PendingInspect,
            original_size_bytes: 170_884_000,
            detected_crs: None,
            unit_scale_to_meter: None,
            anchor_distance_m: None,
            raw_bbox: None,
            percentile_bbox: None,
            transform: None,
            cad_metadata_path: None,
            fingerprint_hash: None,
            duplicate_candidates: vec![],
            inspect_status: None,
            selected_scale: None,
            warnings: vec![],
        }],
    };
    let json = serde_json::to_string_pretty(&manifest).expect("serialize manifest");

    assert!(json.contains("\"source_epsg\": 3826"));
    assert!(json.contains("\"allowed_scales\""));
    assert!(json.contains("1000.0"));
    assert!(json.contains("0.001"));
    assert!(json.contains("\"display_name\": \"DJB-M-SU-監測.dgn.i\""));
    assert!(json.contains("\"original_file_name\": \"DJB-M-SU-監測.dgn.i.dgn\""));
    assert!(json.contains("\"relative_path\""));
}

#[test]
fn source_format_detects_supported_extensions() {
    assert_eq!(source_format_from_path("bridge.ifc"), SourceFormat::Ifc);
    assert_eq!(source_format_from_path("bridge.RVT"), SourceFormat::Rvt);
    assert_eq!(
        source_format_from_path("bridge.dgn.i.dgn"),
        SourceFormat::Dgn
    );
    assert_eq!(source_format_from_path("bridge.DWG"), SourceFormat::Dwg);
    assert_eq!(source_format_from_path("readme.txt"), SourceFormat::Unknown);
}

#[test]
fn discover_sources_skips_unknown_files_and_keeps_large_cad_out_of_git() {
    let tmp = tempfile::tempdir().expect("tempdir");
    fs::write(tmp.path().join("bridge.ifc"), "ifc").expect("ifc");
    fs::write(tmp.path().join("bridge.dgn.i.dgn"), "dgn").expect("dgn");
    fs::write(tmp.path().join("bridge.dwg"), "dwg").expect("dwg");
    fs::write(tmp.path().join("notes.txt"), "skip").expect("txt");

    let sources = discover_sources(tmp.path()).expect("discover sources");
    let formats: Vec<_> = sources.iter().map(|source| source.format).collect();

    assert_eq!(sources.len(), 3);
    assert!(formats.contains(&SourceFormat::Ifc));
    assert!(formats.contains(&SourceFormat::Dgn));
    assert!(formats.contains(&SourceFormat::Dwg));
    assert!(
        sources
            .iter()
            .all(|source| source.status == SourceStatus::PendingInspect)
    );
    assert!(sources.iter().all(|source| source.id.is_ascii()));
}

#[test]
fn discover_sources_generates_unique_ids_for_non_ascii_names() {
    let tmp = tempfile::tempdir().expect("tempdir");
    fs::write(tmp.path().join("主橋.dwg"), "dwg").expect("dwg");
    fs::write(tmp.path().join("主橋塔.dwg"), "dwg").expect("dwg");
    fs::write(tmp.path().join("管理中心_全.dwg"), "dwg").expect("dwg");

    let sources = discover_sources(tmp.path()).expect("discover sources");
    let mut ids: Vec<_> = sources.iter().map(|source| source.id.clone()).collect();
    ids.sort();
    ids.dedup();

    assert_eq!(sources.len(), 3);
    assert_eq!(ids.len(), 3);
    assert!(sources.iter().all(|source| source.id.is_ascii()));
}

#[test]
fn discover_sources_preserves_human_readable_identity() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let nested = tmp.path().join("cad").join("stage");
    fs::create_dir_all(&nested).expect("nested dir");
    fs::write(nested.join("主橋.dwg"), "dwg").expect("dwg");

    let sources = discover_sources(tmp.path()).expect("discover sources");
    let source = sources
        .iter()
        .find(|source| source.original_file_name == "主橋.dwg")
        .expect("source");

    assert_eq!(source.display_name, "主橋");
    assert_eq!(source.original_file_name, "主橋.dwg");
    assert_eq!(
        source.relative_path,
        PathBuf::from("cad").join("stage").join("主橋.dwg")
    );
}

#[test]
fn discover_sources_flags_repeated_cad_like_extensions() {
    let tmp = tempfile::tempdir().expect("tempdir");
    fs::write(tmp.path().join("DJB-M-SU-監測.dgn.i.dgn"), "dgn").expect("dgn");

    let sources = discover_sources(tmp.path()).expect("discover sources");
    let source = sources
        .iter()
        .find(|source| source.original_file_name == "DJB-M-SU-監測.dgn.i.dgn")
        .expect("source");

    assert!(
        source
            .warnings
            .iter()
            .any(|warning| warning.contains("possible_intermediate_or_export_copy"))
    );
}

#[test]
fn scale_classifier_accepts_taiwan_epsg_3826_meter_bounds() {
    let aoi = Aoi::new(120_000.0, 2_400_000.0, 360_000.0, 2_800_000.0);
    let bounds = Bounds2::new(300_000.0, 2_787_000.0, 301_000.0, 2_788_000.0);
    let summary = BoundsSummary::from_raw_and_percentile(bounds, bounds);
    let result = classify_source_scale(&summary, &aoi, &[1000.0, 1.0, 0.1, 0.01, 0.001]);

    assert_eq!(result.selected_scale, Some(1.0));
    assert_eq!(result.status, "inside_aoi");
}

#[test]
fn scale_classifier_detects_centimeter_like_coordinates() {
    let aoi = Aoi::new(120_000.0, 2_400_000.0, 360_000.0, 2_800_000.0);
    let bounds = Bounds2::new(30_000_000.0, 278_700_000.0, 30_100_000.0, 278_800_000.0);
    let summary = BoundsSummary::from_raw_and_percentile(bounds, bounds);
    let result = classify_source_scale(&summary, &aoi, &[1000.0, 1.0, 0.1, 0.01, 0.001]);

    assert_eq!(result.selected_scale, Some(0.01));
    assert_eq!(result.status, "inside_aoi");
}

#[test]
fn scale_classifier_detects_millimeter_like_coordinates() {
    let aoi = Aoi::new(120_000.0, 2_400_000.0, 360_000.0, 2_800_000.0);
    let bounds = Bounds2::new(
        300_000_000.0,
        2_787_000_000.0,
        301_000_000.0,
        2_788_000_000.0,
    );
    let summary = BoundsSummary::from_raw_and_percentile(bounds, bounds);
    let result = classify_source_scale(&summary, &aoi, &[1000.0, 1.0, 0.1, 0.01, 0.001]);

    assert_eq!(result.selected_scale, Some(0.001));
    assert_eq!(result.status, "inside_aoi");
}

#[test]
fn scale_classifier_uses_percentile_bounds_when_raw_bbox_has_stray_points() {
    let aoi = Aoi::new(120_000.0, 2_400_000.0, 360_000.0, 2_800_000.0);
    let raw_bounds = Bounds2::new(-9_000_000.0, -9_000_000.0, 9_000_000.0, 9_000_000.0);
    let percentile_bounds = Bounds2::new(300_000.0, 2_787_000.0, 301_000.0, 2_788_000.0);
    let summary = BoundsSummary::from_raw_and_percentile(raw_bounds, percentile_bounds);
    let result = classify_source_scale(&summary, &aoi, &[1000.0, 1.0, 0.1, 0.01, 0.001]);

    assert_eq!(result.selected_scale, Some(1.0));
    assert!(
        result
            .warnings
            .iter()
            .any(|warning| warning.contains("raw bbox"))
    );
}

#[test]
fn scale_classifier_quarantines_far_away_model() {
    let aoi = Aoi::new(120_000.0, 2_400_000.0, 360_000.0, 2_800_000.0);
    let bounds = Bounds2::new(4_000_000.0, 6_000_000.0, 4_100_000.0, 6_100_000.0);
    let summary = BoundsSummary::from_raw_and_percentile(bounds, bounds);
    let result = classify_source_scale(&summary, &aoi, &[1000.0, 1.0, 0.1, 0.01, 0.001]);

    assert_eq!(result.selected_scale, None);
    assert_eq!(result.status, "outside_aoi");
    assert!(
        result
            .warnings
            .iter()
            .any(|warning| warning.contains("outside AOI"))
    );
}

#[test]
fn source_transform_declares_canonical_space() {
    let transform = SourceTransform::identity("EPSG:3826", 1.0);

    assert_eq!(transform.canonical_crs, "EPSG:3826");
    assert_eq!(
        transform.canonical_space,
        "EPSG:3826 meters / local ENU / Z-up"
    );
    assert_eq!(transform.scale, [1.0, 1.0, 1.0]);
}

#[test]
fn decide_source_status_approves_inside_aoi_3d_source() {
    let aoi = Aoi::new(120_000.0, 2_400_000.0, 360_000.0, 2_800_000.0);
    let bounds = Bounds2::new(300_000.0, 2_787_000.0, 301_000.0, 2_788_000.0);
    let summary = BoundsSummary::from_raw_and_percentile(bounds, bounds);
    let status = decide_source_status(summary, 20.0, &aoi, &[1000.0, 1.0, 0.1, 0.01, 0.001]);

    assert_eq!(status.status, SourceStatus::Approved);
    assert_eq!(status.selected_scale, Some(1.0));
}

#[test]
fn decide_source_status_quarantines_flat_2d_source() {
    let aoi = Aoi::new(120_000.0, 2_400_000.0, 360_000.0, 2_800_000.0);
    let bounds = Bounds2::new(300_000.0, 2_787_000.0, 301_000.0, 2_788_000.0);
    let summary = BoundsSummary::from_raw_and_percentile(bounds, bounds);
    let status = decide_source_status(summary, 0.001, &aoi, &[1000.0, 1.0, 0.1, 0.01, 0.001]);

    assert_eq!(status.status, SourceStatus::Quarantined);
    assert!(status.warnings.iter().any(|warning| warning.contains("2D")));
}

#[test]
fn geometry_fingerprint_detects_probable_duplicate_sources() {
    let a = GeometryFingerprint {
        source_id: "bridge-ifc".to_string(),
        vertex_count: 100_000,
        triangle_count: 180_000,
        bbox: [300_000.0, 2_787_000.0, 0.0, 301_000.0, 2_788_000.0, 60.0],
        surface_area_m2: 125_000.0,
        hash: "a".to_string(),
    };
    let b = GeometryFingerprint {
        source_id: "bridge-dgn".to_string(),
        vertex_count: 100_250,
        triangle_count: 179_900,
        bbox: [300_000.2, 2_787_000.1, 0.0, 301_000.1, 2_788_000.2, 60.1],
        surface_area_m2: 125_100.0,
        hash: "b".to_string(),
    };

    let score = duplicate_candidate_score(&a, &b);
    assert!(score >= 0.95);
}

#[test]
fn cad_probe_summary_marks_old_and_preferred_oda_converter() {
    let json = r#"{
      "tools": {
        "ogrinfo": {"found": true, "source": "C:\\ms4w_MSSQL\\GDAL\\ogrinfo.exe", "version": null},
        "ogr2ogr": {"found": true, "source": "C:\\ms4w_MSSQL\\GDAL\\ogr2ogr.exe", "version": null},
        "oda_file_converter": {
          "found": true,
          "source": "C:\\Program Files\\ODA\\ODAFileConverter 27.1.0\\ODAFileConverter.exe",
          "version": "27.1.0.0",
          "version_risk": "acceptable_baseline"
        }
      },
      "oda_file_converters": [
        {
          "found": true,
          "name": "ODAFileConverter.exe",
          "source": "C:\\Program Files\\ODA\\ODAFileConverter 27.1.0\\ODAFileConverter.exe",
          "version": "27.1.0.0",
          "version_major": 27,
          "version_minor": 1,
          "version_build": 0,
          "version_revision": 0,
          "version_risk": "acceptable_baseline",
          "last_write_time": "2026-02-11T15:30:14.0000000+08:00"
        },
        {
          "found": true,
          "name": "ODAFileConverter.exe",
          "source": "C:\\bin\\ODAFileConverter\\ODAFileConverter.exe",
          "version": "20.12.0.0",
          "version_major": 20,
          "version_minor": 12,
          "version_build": 0,
          "version_revision": 0,
          "version_risk": "too_old_for_2026_cad_delivery",
          "last_write_time": "2023-04-23T11:56:10.0000000+08:00"
        }
      ],
      "preferred_oda_file_converter": {
        "found": true,
        "name": "ODAFileConverter.exe",
        "source": "C:\\Program Files\\ODA\\ODAFileConverter 27.1.0\\ODAFileConverter.exe",
        "version": "27.1.0.0",
        "version_major": 27,
        "version_minor": 1,
        "version_build": 0,
        "version_revision": 0,
        "version_risk": "acceptable_baseline",
        "last_write_time": "2026-02-11T15:30:14.0000000+08:00"
      },
      "file_count": 8,
      "cad_file_count": 7,
      "extension_distribution": [
        {"extension": ".dwg", "count": 4, "total_bytes": 149951738},
        {"extension": ".dgn", "count": 3, "total_bytes": 240211456},
        {"extension": ".ifc", "count": 1, "total_bytes": 117439099}
      ],
      "cad_files": []
    }"#;

    let summary: CadProbeSummary = serde_json::from_str(json).expect("parse probe summary");

    assert_eq!(summary.cad_file_count, 7);
    assert_eq!(
        summary.preferred_oda_file_converter.version.as_deref(),
        Some("27.1.0.0")
    );
    assert_eq!(
        summary.tools.oda_file_converter.version_risk.as_deref(),
        Some("acceptable_baseline")
    );
    assert!(
        summary
            .oda_file_converters
            .iter()
            .any(|tool| tool.version_risk.as_deref() == Some("too_old_for_2026_cad_delivery"))
    );
}

#[test]
fn read_cad_probe_summary_loads_probe_report_from_disk() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let path = tmp.path().join("cad_probe_report.json");
    fs::write(
        &path,
        r#"{
          "tools": {
            "ogrinfo": {"found": false, "source": null, "version": null},
            "ogr2ogr": {"found": false, "source": null, "version": null},
            "oda_file_converter": {"found": false, "source": null, "version": null, "version_risk": "missing"}
          },
          "oda_file_converters": [],
          "preferred_oda_file_converter": {
            "found": false,
            "name": "ODAFileConverter.exe",
            "source": null,
            "version": null,
            "version_major": 0,
            "version_minor": 0,
            "version_build": 0,
            "version_revision": 0,
            "version_risk": "missing",
            "last_write_time": null
          },
          "file_count": 0,
          "cad_file_count": 0,
          "extension_distribution": [],
          "cad_files": []
        }"#,
    )
    .expect("write probe report");

    let summary = read_cad_probe_summary(&path).expect("read probe report");

    assert_eq!(summary.file_count, 0);
    assert_eq!(
        summary.preferred_oda_file_converter.version_risk.as_deref(),
        Some("missing")
    );
}

#[test]
fn cad_hierarchy_dump_preserves_dgn_metadata_buckets() {
    let dump = CadHierarchyDump {
        source_id: "bridge-dgn".to_string(),
        models: vec![CadModel {
            name: "Default".to_string(),
            element_count: 120,
        }],
        references: vec![CadReference {
            name: "pier-ref".to_string(),
            path: "pier.dgn".to_string(),
        }],
        levels: vec![CadLevel {
            name: "Cable".to_string(),
            element_count: 80,
        }],
        cells: vec![],
        shared_cells: vec![],
        attachments: vec![],
        element_classes: vec!["Primary".to_string()],
        materials: vec![CadMaterial {
            name: "concrete".to_string(),
            color_rgba: [0.8, 0.8, 0.78, 1.0],
        }],
        line_styles: vec!["ByLevel".to_string()],
        warnings: vec![],
    };

    let json = serde_json::to_value(&dump).expect("serialize CAD dump");
    assert!(json.get("models").is_some());
    assert!(json.get("references").is_some());
    assert!(json.get("levels").is_some());
    assert!(json.get("cells").is_some());
    assert!(json.get("shared_cells").is_some());
    assert!(json.get("attachments").is_some());
    assert!(json.get("element_classes").is_some());
    assert!(json.get("materials").is_some());
    assert!(json.get("line_styles").is_some());
}

#[test]
fn inspect_writes_empty_cad_metadata_sidecars_for_dgn_and_dwg() {
    let tmp = tempfile::tempdir().expect("tempdir");
    fs::write(tmp.path().join("a.dgn"), "dgn").expect("dgn");
    fs::write(tmp.path().join("b.dwg"), "dwg").expect("dwg");
    fs::write(tmp.path().join("c.ifc"), "ifc").expect("ifc");

    let mut sources = discover_sources(tmp.path()).expect("discover sources");
    let output = tmp.path().join("out");
    write_empty_cad_metadata_dumps(&mut sources, &output).expect("write CAD metadata");

    let cad_sources: Vec<_> = sources
        .iter()
        .filter(|source| matches!(source.format, SourceFormat::Dgn | SourceFormat::Dwg))
        .collect();
    assert_eq!(cad_sources.len(), 2);
    for source in cad_sources {
        let relative_path = source
            .cad_metadata_path
            .as_ref()
            .expect("cad metadata path");
        let metadata_path = output.join(relative_path);
        assert!(metadata_path.exists());

        let dump: CadHierarchyDump =
            serde_json::from_slice(&fs::read(&metadata_path).expect("read metadata sidecar"))
                .expect("parse metadata sidecar");
        assert_eq!(dump.source_id, source.id);
        assert!(dump.models.is_empty());
        assert!(
            dump.warnings
                .iter()
                .any(|warning| warning.contains("CAD hierarchy probe unavailable"))
        );
    }

    let ifc_source = sources
        .iter()
        .find(|source| source.format == SourceFormat::Ifc)
        .expect("IFC source");
    assert!(ifc_source.cad_metadata_path.is_none());
}

#[test]
fn inspect_removes_stale_cad_metadata_sidecars_before_writing() {
    let tmp = tempfile::tempdir().expect("tempdir");
    fs::write(tmp.path().join("a.dgn"), "dgn").expect("dgn");

    let mut sources = discover_sources(tmp.path()).expect("discover sources");
    let output = tmp.path().join("out");
    let stale_dir = output.join("cad_metadata");
    fs::create_dir_all(&stale_dir).expect("stale dir");
    fs::write(stale_dir.join("stale.json"), "{}").expect("stale file");

    write_empty_cad_metadata_dumps(&mut sources, &output).expect("write CAD metadata");

    let sidecars: Vec<_> = fs::read_dir(&stale_dir)
        .expect("read sidecars")
        .map(|entry| entry.expect("entry").file_name())
        .collect();

    assert_eq!(sidecars.len(), 1);
    assert_ne!(sidecars[0], "stale.json");
}

#[test]
fn cad_conversion_report_entry_serializes_output_contract() {
    let entry = CadConversionReportEntry {
        source_id: "djb-m-su-dwg-a1b2c3d4".to_string(),
        source_display_name: "DJB-M-SU-監測".to_string(),
        source_original_file_name: "DJB-M-SU-監測.dwg".to_string(),
        source_relative_path: PathBuf::from("DJB-M-SU-監測.dwg"),
        input_path: PathBuf::from(
            r"C:\Users\stw_s\Desktop\ifc_to_3dtiles\sample_files\淡江大橋移交模型\DJB-M-SU-監測.dwg",
        ),
        input_format: SourceFormat::Dwg,
        converted_path: Some(PathBuf::from(
            r"C:\Users\stw_s\Desktop\ifc_to_3dtiles\out\oda_normalized\djb-m-su-dwg-a1b2c3d4\DJB-M-SU-監測_R2018.dwg",
        )),
        converted_format: Some("dwg".to_string()),
        oda_version: Some("27.1.0.0".to_string()),
        target_version: "ACAD2018".to_string(),
        target_format: "DWG".to_string(),
        success: true,
        status: CadConversionStatus::Success,
        input_sha256: "inputhex".to_string(),
        converted_sha256: Some("convertedhex".to_string()),
        bbox_before: None,
        bbox_after: Some(serde_json::json!({
            "raw": null,
            "percentile": null
        })),
        level_count_after: None,
        material_count_after: None,
        fingerprint_after: None,
        warnings: vec![],
        command: None,
        exit_code: None,
    };

    let json = serde_json::to_value(&entry).expect("serialize conversion entry");
    assert_eq!(json["source_id"], "djb-m-su-dwg-a1b2c3d4");
    assert_eq!(json["source_display_name"], "DJB-M-SU-監測");
    assert_eq!(json["source_original_file_name"], "DJB-M-SU-監測.dwg");
    assert_eq!(json["source_relative_path"], "DJB-M-SU-監測.dwg");
    assert_eq!(json["input_format"], "dwg");
    assert_eq!(json["converted_format"], "dwg");
    assert_eq!(json["oda_version"], "27.1.0.0");
    assert_eq!(json["target_version"], "ACAD2018");
    assert_eq!(json["target_format"], "DWG");
    assert_eq!(json["success"], true);
    assert_eq!(json["status"], "success");
    assert!(json["bbox_before"].is_null());
    assert!(json["bbox_after"]["raw"].is_null());

    let parsed: CadConversionReportEntry =
        serde_json::from_value(json).expect("deserialize conversion entry");
    assert_eq!(parsed.status, CadConversionStatus::Success);
    assert_eq!(parsed.converted_sha256.as_deref(), Some("convertedhex"));
}

#[test]
fn normalized_cad_inspect_report_entry_serializes_bbox_contract() {
    let entry = NormalizedCadInspectReportEntry {
        source_id: "djb-m-su-dwg-0c82de78".to_string(),
        source_original_file_name: "DJB-M-SU-監測.dwg".to_string(),
        converted_path: PathBuf::from(
            r"C:\Users\stw_s\Desktop\ifc_to_3dtiles\out\oda_normalized\djb-m-su-dwg-0c82de78\DJB-M-SU-監測.dwg",
        ),
        inspect_success: true,
        ogrinfo_path: Some(PathBuf::from(r"C:\ms4w_MSSQL\GDAL\ogrinfo.exe")),
        exit_code: Some(0),
        bbox_before: None,
        bbox_after: Some(serde_json::json!({
            "raw": [300000.0, 2787000.0, 0.0, 301000.0, 2788000.0, 80.0],
            "percentile": null
        })),
        scale_candidates_after: vec![1.0],
        level_count_after: Some(12),
        material_count_after: None,
        warnings: vec![],
        command: Some(vec![
            "ogrinfo".to_string(),
            "-so".to_string(),
            "DJB-M-SU-監測.dwg".to_string(),
        ]),
    };

    let json = serde_json::to_value(&entry).expect("serialize normalized inspect entry");
    assert_eq!(json["source_id"], "djb-m-su-dwg-0c82de78");
    assert_eq!(json["inspect_success"], true);
    assert_eq!(json["bbox_after"]["raw"][0], 300000.0);
    assert_eq!(json["scale_candidates_after"][0], 1.0);
    assert_eq!(json["level_count_after"], 12);

    let parsed: NormalizedCadInspectReportEntry =
        serde_json::from_value(json).expect("deserialize normalized inspect entry");
    assert!(parsed.inspect_success);
    assert_eq!(parsed.scale_candidates_after, vec![1.0]);
}

#[test]
fn dxf_wkt_scanner_parses_polyhedral_surface_z() {
    let scan = scan_wkt_coordinates(
        "POLYHEDRALSURFACE Z (((292109.5 2785256.5 -0.25,292109.2 2785256.6 0.25)))",
    )
    .expect("scan WKT coordinates");

    assert_eq!(scan.geometry_type, "POLYHEDRALSURFACE");
    assert!(scan.has_z);
    assert_eq!(scan.points.len(), 2);
    assert_eq!(
        scan.bbox,
        [292109.2, 2785256.5, -0.25, 292109.5, 2785256.6, 0.25]
    );
}

#[test]
fn ogrinfo_entity_parser_extracts_feature_metadata_and_bbox() {
    let text = r#"
OGRFeature(entities):0
  FID (Integer) = 0
  Layer (String) = 靜態應變計
  SubClasses (String) = AcDbEntity:AcDbBlockReference
  Linetype (String) = ByLayer
  EntityHandle (String) = 14C5
  Style = PEN(c:#000000,w:2.1g)
  POLYHEDRALSURFACE Z (((292109.5 2785256.5 -0.25,292109.2 2785256.6 0.25)))
"#;

    let entities = parse_ogrinfo_entities("bridge-dwg", text);

    assert_eq!(entities.len(), 1);
    assert_eq!(entities[0].source_id, "bridge-dwg");
    assert_eq!(entities[0].fid, 0);
    assert_eq!(entities[0].layer, "靜態應變計");
    assert_eq!(
        entities[0].subclasses.as_deref(),
        Some("AcDbEntity:AcDbBlockReference")
    );
    assert_eq!(entities[0].entity_handle.as_deref(), Some("14C5"));
    assert_eq!(
        entities[0].geometry_type.as_deref(),
        Some("POLYHEDRALSURFACE")
    );
    assert_eq!(
        entities[0].bbox,
        Some([292109.2, 2785256.5, -0.25, 292109.5, 2785256.6, 0.25])
    );
}

#[test]
fn entity_stats_use_percentile_bbox_for_scale_and_ignore_outlier() {
    let mut entities = Vec::new();
    for idx in 0..1000 {
        let x = 292000.0 + (idx % 20) as f64;
        let y = 2785000.0 + (idx / 20) as f64;
        entities.push(CadEntity::with_bbox(
            "bridge-dwg",
            idx,
            "Cable",
            "LINESTRING",
            [x, y, 1.0, x + 1.0, y + 1.0, 5.0],
            2,
            true,
        ));
    }
    entities.push(CadEntity::with_bbox(
        "bridge-dwg",
        9999,
        "Garbage",
        "LINESTRING",
        [-2_344_516.0, 0.0, 0.0, -2_344_500.0, 10.0, 0.0],
        2,
        false,
    ));

    let stats = summarize_entities("bridge-dwg", &entities, &[1000.0, 1.0, 0.1, 0.01, 0.001]);

    assert_eq!(stats.entity_count, 1001);
    assert_eq!(stats.parsed_entity_count, 1001);
    assert_eq!(stats.selected_scale, Some(1.0));
    assert_eq!(stats.inspect_status, "approved");
    assert!(stats.raw_bbox[0] < 0.0);
    assert!(stats.percentile_bbox[0] > 291000.0);
    assert_eq!(stats.layer_histogram.get("Cable"), Some(&1000));
}

#[test]
fn dxf_entity_fingerprint_is_stable_for_same_stats() {
    let stats = CadEntityStats {
        source_id: "bridge-dwg".to_string(),
        entity_count: 10,
        parsed_entity_count: 9,
        skipped_entity_count: 1,
        vertex_count: 200,
        raw_bbox: [0.0, 0.0, 0.0, 10.0, 10.0, 2.0],
        percentile_bbox: [1.0, 1.0, 0.0, 9.0, 9.0, 2.0],
        z_range: 2.0,
        selected_scale: Some(1.0),
        inspect_status: "approved".to_string(),
        layer_histogram: std::collections::BTreeMap::from([("Cable".to_string(), 9)]),
        geometry_type_histogram: std::collections::BTreeMap::from([(
            "POLYHEDRALSURFACE".to_string(),
            9,
        )]),
        fingerprint_hash: String::new(),
        warnings: vec![],
    };

    let first = entity_fingerprint_hash(&stats);
    let second = entity_fingerprint_hash(&stats);

    assert_eq!(first, second);
    assert!(first.len() >= 16);
}

#[test]
fn entity_inspect_sqlite_schema_accepts_sources_entities_and_stats() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let db_path = tmp.path().join("project_inspect.db");
    let entity = CadEntity::with_bbox(
        "bridge-dwg",
        1,
        "Cable",
        "POLYHEDRALSURFACE",
        [292000.0, 2785000.0, 0.0, 292001.0, 2785001.0, 2.0],
        8,
        true,
    );
    let stats = summarize_entities("bridge-dwg", &[entity.clone()], &[1.0]);

    write_entity_inspect_db(&db_path, &[entity], &[stats]).expect("write entity inspect db");

    let conn = rusqlite::Connection::open(&db_path).expect("open sqlite");
    let entity_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM entities", [], |row| row.get(0))
        .expect("count entities");
    let stats_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM source_stats", [], |row| row.get(0))
        .expect("count stats");

    assert_eq!(entity_count, 1);
    assert_eq!(stats_count, 1);
}

#[test]
fn inspect_review_scores_probable_duplicate_dwg_sources() {
    let first = review_stats(
        "djb-m-su-dwg-0c82de78",
        [292000.0, 2785000.0, -40.0, 293000.0, 2786000.0, 170.0],
        24_640,
        2_696_555,
        [
            ("_CIVIL_CONSTRUCTION", 18_439),
            ("Cable", 755),
            ("STEEL", 576),
        ],
    );
    let second = review_stats(
        "dwg-850173d8",
        [292001.0, 2785001.0, -40.0, 293001.0, 2786001.0, 170.2],
        24_077,
        2_677_659,
        [
            ("_CIVIL_CONSTRUCTION", 18_439),
            ("Cable", 755),
            ("STEEL", 576),
        ],
    );

    let score = duplicate_review_score(&first, &second);

    assert!(score >= 0.9, "score was {score}");
}

#[test]
fn inspect_review_explains_quarantine_without_calling_it_2d_when_z_range_is_real() {
    let source = InspectReviewSource::from_stats(
        "djb-m-su-dwg-0c82de78",
        "DJB-M-SU-監測.dwg",
        "dwg",
        "quarantined",
        &review_stats(
            "djb-m-su-dwg-0c82de78",
            [-2344516.9, 2784696.2, -40.2, 292398.9, 3730959.0, 169.78],
            24_640,
            2_696_555,
            [
                ("_CIVIL_CONSTRUCTION", 18_439),
                ("Cable", 755),
                ("STEEL", 576),
            ],
        ),
        vec!["source bounds outside AOI for all allowed scales".to_string()],
    );

    assert!(
        source
            .quarantine_reasons
            .iter()
            .any(|reason| reason.contains("超出 AOI"))
    );
    assert!(
        source
            .quarantine_reasons
            .iter()
            .any(|reason| reason.contains("不是 2D"))
    );
    assert!(
        source
            .quarantine_reasons
            .iter()
            .all(|reason| !reason.contains("可能是 2D"))
    );
}

#[test]
fn inspect_review_html_contains_source_status_bbox_warnings_and_duplicate_score() {
    let mut bridge_a = InspectReviewSource::from_stats(
        "djb-m-su-dwg-0c82de78",
        "DJB-M-SU-監測.dwg",
        "dwg",
        "quarantined",
        &review_stats(
            "djb-m-su-dwg-0c82de78",
            [292000.0, 2785000.0, -40.0, 293000.0, 2786000.0, 170.0],
            24_640,
            2_696_555,
            [
                ("_CIVIL_CONSTRUCTION", 18_439),
                ("Cable", 755),
                ("STEEL", 576),
            ],
        ),
        vec!["source bounds outside AOI for all allowed scales".to_string()],
    );
    bridge_a.add_duplicate_candidate("dwg-850173d8", "主橋.dwg", 0.96);
    let report = InspectReviewReport {
        project_id: "淡江大橋移交模型".to_string(),
        generated_at: "test".to_string(),
        source_count: 8,
        sources: vec![bridge_a],
    };

    let html = render_review_html(&report);

    assert!(html.contains("Phase 1D Inspect Review"));
    assert!(html.contains("DJB-M-SU-監測.dwg"));
    assert!(html.contains("quarantined"));
    assert!(html.contains("P0.5/P99.5"));
    assert!(html.contains("source bounds outside AOI"));
    assert!(html.contains("主橋.dwg"));
    assert!(html.contains("96.0%"));
}

#[test]
fn inspect_review_can_build_report_from_sqlite_and_manifest() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let db_path = tmp.path().join("project_inspect.db");
    let entity = CadEntity::with_bbox(
        "dwg-12d5f1b6",
        1,
        "BridgeTower",
        "POLYHEDRALSURFACE",
        [292000.0, 2785000.0, 0.0, 292001.0, 2785001.0, 30.0],
        8,
        true,
    );
    let stats = summarize_entities("dwg-12d5f1b6", &[entity.clone()], &[1.0]);
    write_entity_inspect_db(&db_path, &[entity], &[stats]).expect("write db");
    let manifest_path = tmp.path().join("source_manifest.json");
    fs::write(
        &manifest_path,
        r#"{
          "project_id": "淡江大橋移交模型",
          "source_epsg": 3826,
          "anchor_source_id": null,
          "allowed_scales": [1000.0, 1.0, 0.1, 0.01, 0.001],
          "sources": [
            {
              "id": "dwg-12d5f1b6",
              "display_name": "主橋塔",
              "original_file_name": "主橋塔.dwg",
              "relative_path": "主橋塔.dwg",
              "path": "C:\\sample\\主橋塔.dwg",
              "format": "dwg",
              "status": "approved",
              "original_size_bytes": 25339290,
              "detected_crs": null,
              "unit_scale_to_meter": 1.0,
              "anchor_distance_m": null,
              "raw_bbox": null,
              "percentile_bbox": null,
              "transform": null,
              "cad_metadata_path": null,
              "fingerprint_hash": null,
              "duplicate_candidates": [],
              "inspect_status": "approved",
              "selected_scale": 1.0,
              "warnings": []
            }
          ]
        }"#,
    )
    .expect("write manifest");

    let report = build_review_report_from_db(&db_path, &manifest_path).expect("build report");

    assert_eq!(report.project_id, "淡江大橋移交模型");
    assert_eq!(report.source_count, 1);
    assert_eq!(report.sources[0].original_file_name, "主橋塔.dwg");
    assert_eq!(report.sources[0].inspect_status, "approved");
    assert_eq!(report.sources[0].selected_scale, Some(1.0));
}

#[test]
fn phase1e_duplicate_compare_recommends_larger_source_over_duplicate() {
    let monitor = review_stats(
        "djb-m-su-dwg-0c82de78",
        [-2344516.9, 2784696.2, -40.2, 292398.9, 3730959.0, 169.78],
        24_640,
        2_696_555,
        [
            ("_CIVIL_CONSTRUCTION", 18_439),
            ("Cable", 755),
            ("STEEL", 576),
        ],
    );
    let main_bridge = review_stats(
        "dwg-850173d8",
        [-2344516.9, 2784696.2, -16.4, 292398.9, 3730959.0, 166.39],
        24_077,
        2_677_659,
        [
            ("_CIVIL_CONSTRUCTION", 18_439),
            ("Cable", 755),
            ("STEEL", 576),
        ],
    );

    let pair = compare_duplicate_pair("DJB-M-SU-監測.dwg", &monitor, "主橋.dwg", &main_bridge);

    assert!(pair.score > 0.9);
    assert_eq!(pair.retain_source_id, "djb-m-su-dwg-0c82de78");
    assert_eq!(pair.reject_source_id, "dwg-850173d8");
    assert!(pair.recommendation_reason.contains("entity count 較高"));
    assert!(pair.layer_count_diff.contains_key("_CIVIL_CONSTRUCTION"));
}

#[test]
fn phase1e_outlier_detector_finds_far_entity_largest_bbox_and_z_range() {
    let records = vec![
        EntityBboxRecord::new(
            "dwg-dd37eec7",
            1,
            "normal",
            Some("A1".to_string()),
            Some("POLYHEDRALSURFACE".to_string()),
            20,
            [292000.0, 2785000.0, 1.0, 292010.0, 2785010.0, 10.0],
        ),
        EntityBboxRecord::new(
            "dwg-dd37eec7",
            2,
            "far_layer",
            Some("FAR".to_string()),
            Some("POLYHEDRALSURFACE".to_string()),
            20,
            [
                292365000.0,
                2785739000.0,
                0.0,
                292365795.0,
                2785739723.0,
                10.0,
            ],
        ),
        EntityBboxRecord::new(
            "dwg-dd37eec7",
            3,
            "tower_z",
            Some("Z1".to_string()),
            Some("LINESTRING".to_string()),
            2,
            [292050.0, 2785050.0, 0.0, 292055.0, 2785055.0, 18109.0],
        ),
    ];

    let report = detect_entity_outliers("dwg-dd37eec7", "管理中心_全.dwg", &records, 5);

    assert!(
        report
            .outliers
            .iter()
            .any(|outlier| outlier.fid == 2 && outlier.reason == "far_from_source_center")
    );
    assert!(
        report
            .outliers
            .iter()
            .any(|outlier| outlier.fid == 2 && outlier.reason == "largest_bbox_diagonal")
    );
    assert!(
        report
            .outliers
            .iter()
            .any(|outlier| outlier.fid == 3 && outlier.reason == "largest_z_range")
    );
    assert!(
        report
            .layer_outliers
            .iter()
            .any(|layer| layer.layer == "far_layer" && layer.entity_count == 1)
    );
}

#[test]
fn phase1e_approval_classifier_splits_approved_rejected_and_needs_review_sources() {
    let mut approved = InspectReviewSource::from_stats(
        "dwg-12d5f1b6",
        "主橋塔.dwg",
        "dwg",
        "approved",
        &review_stats(
            "dwg-12d5f1b6",
            [292106.8, 2785254.6, -4.8, 292180.2, 2785518.2, 186.0],
            1_314,
            692_642,
            [("電梯軌道", 854)],
        ),
        vec![],
    );
    approved.selected_scale = Some(1.0);
    let monitor = InspectReviewSource::from_stats(
        "djb-m-su-dwg-0c82de78",
        "DJB-M-SU-監測.dwg",
        "dwg",
        "quarantined",
        &review_stats(
            "djb-m-su-dwg-0c82de78",
            [-2344516.9, 2784696.2, -40.2, 292398.9, 3730959.0, 169.78],
            24_640,
            2_696_555,
            [("_CIVIL_CONSTRUCTION", 18_439)],
        ),
        vec![],
    );
    let main_bridge = InspectReviewSource::from_stats(
        "dwg-850173d8",
        "主橋.dwg",
        "dwg",
        "quarantined",
        &review_stats(
            "dwg-850173d8",
            [-2344516.9, 2784696.2, -16.4, 292398.9, 3730959.0, 166.39],
            24_077,
            2_677_659,
            [("_CIVIL_CONSTRUCTION", 18_439)],
        ),
        vec![],
    );
    let dgn = InspectReviewSource {
        source_id: "dgn-i-dgn-cd887b3a".to_string(),
        display_name: "管理中心_全".to_string(),
        original_file_name: "管理中心_全.dgn.i.dgn".to_string(),
        format: "dgn".to_string(),
        inspect_status: "needs_alternative_route".to_string(),
        selected_scale: None,
        entity_count: 0,
        parsed_entity_count: 0,
        skipped_entity_count: 0,
        vertex_count: 0,
        raw_bbox: None,
        percentile_bbox: None,
        z_range: None,
        fingerprint_hash: None,
        layer_histogram: Default::default(),
        geometry_type_histogram: Default::default(),
        warnings: vec!["DGN needs alternative route: ODA invalid group code".to_string()],
        quarantine_reasons: vec![],
        duplicate_candidates: vec![],
    };
    let duplicate = compare_duplicate_pair(
        "DJB-M-SU-監測.dwg",
        &monitor_stats(),
        "主橋.dwg",
        &main_bridge_stats(),
    );

    let manifests =
        classify_approval_manifests(&[approved, monitor, main_bridge, dgn], &[duplicate]);

    assert_source(&manifests.approved.sources, "dwg-12d5f1b6");
    assert_source(&manifests.rejected.sources, "dwg-850173d8");
    assert_source(&manifests.needs_review.sources, "djb-m-su-dwg-0c82de78");
    assert_source(&manifests.needs_review.sources, "dgn-i-dgn-cd887b3a");
}

#[test]
fn phase1e_html_section_contains_duplicate_outlier_and_manifest_summary() {
    let duplicate = compare_duplicate_pair(
        "DJB-M-SU-監測.dwg",
        &monitor_stats(),
        "主橋.dwg",
        &main_bridge_stats(),
    );
    let outliers = detect_entity_outliers(
        "dwg-dd37eec7",
        "管理中心_全.dwg",
        &[EntityBboxRecord::new(
            "dwg-dd37eec7",
            9,
            "S-BEAM-CONC",
            Some("H9".to_string()),
            Some("POLYHEDRALSURFACE".to_string()),
            100,
            [0.0, 0.0, 0.0, 292365795.0, 2785739723.0, 18109.0],
        )],
        3,
    );
    let manifests = classify_approval_manifests(&[], &[duplicate.clone()]);

    let html = render_phase1e_html_section(&[duplicate], Some(&outliers), &manifests);

    assert!(html.contains("Phase 1E QA"));
    assert!(html.contains("DJB-M-SU-監測.dwg"));
    assert!(html.contains("主橋.dwg"));
    assert!(html.contains("管理中心_全.dwg"));
    assert!(html.contains("S-BEAM-CONC"));
    assert!(html.contains("approved_sources.json"));
}

#[test]
fn phase1f_publish_skeleton_only_publishes_approved_sources() {
    let manifest = phase1f_project_manifest();
    let approvals = phase1f_approval_manifests();
    let converted_paths = BTreeMap::from([
        (
            "dwg-12d5f1b6".to_string(),
            PathBuf::from(r"C:\normalized\dwg-12d5f1b6\主橋塔.dxf"),
        ),
        (
            "dwg-850173d8".to_string(),
            PathBuf::from(r"C:\normalized\dwg-850173d8\主橋.dxf"),
        ),
        (
            "dwg-dd37eec7".to_string(),
            PathBuf::from(r"C:\normalized\dwg-dd37eec7\管理中心_全.dxf"),
        ),
    ]);

    let skeleton = build_publish_skeleton(&manifest, &approvals, &converted_paths);

    assert_eq!(skeleton.sources_manifest.sources.len(), 1);
    assert_eq!(
        skeleton.sources_manifest.sources[0].source_id,
        "dwg-12d5f1b6"
    );
    assert!(
        skeleton
            .sources_manifest
            .sources
            .iter()
            .all(|source| source.approval_decision == "approved")
    );
    assert!(
        skeleton
            .sources_manifest
            .sources
            .iter()
            .all(|source| source.source_id != "dwg-850173d8")
    );
    assert!(
        skeleton
            .sources_manifest
            .sources
            .iter()
            .all(|source| source.source_id != "dwg-dd37eec7")
    );
}

#[test]
fn phase1f_debug_overlay_keeps_rejected_and_needs_review_metadata_out_of_publish() {
    let manifest = phase1f_project_manifest();
    let approvals = phase1f_approval_manifests();
    let skeleton = build_publish_skeleton(&manifest, &approvals, &BTreeMap::new());

    let rejected = skeleton
        .debug_overlays
        .sources
        .iter()
        .find(|source| source.source_id == "dwg-850173d8")
        .expect("rejected overlay");
    assert_eq!(rejected.approval_decision, "rejected");
    assert_eq!(
        rejected.duplicate_of.as_deref(),
        Some("djb-m-su-dwg-0c82de78")
    );
    assert!(rejected.bbox.is_some());

    let dgn = skeleton
        .debug_overlays
        .sources
        .iter()
        .find(|source| source.source_id == "dgn-i-dgn-cd887b3a")
        .expect("DGN overlay metadata");
    assert_eq!(dgn.approval_decision, "needs_review");
    assert!(dgn.bbox.is_none());
    assert!(
        dgn.warnings
            .iter()
            .any(|warning| warning.contains("no bbox available"))
    );
}

#[test]
fn phase1f_normalized_manifest_preserves_source_id_and_traceability_without_copying_cad() {
    let manifest = phase1f_project_manifest();
    let approvals = phase1f_approval_manifests();
    let converted_paths = BTreeMap::from([(
        "dwg-12d5f1b6".to_string(),
        PathBuf::from(r"C:\normalized\dwg-12d5f1b6\主橋塔.dxf"),
    )]);

    let skeleton = build_publish_skeleton(&manifest, &approvals, &converted_paths);
    let normalized = skeleton
        .normalized_sources
        .iter()
        .find(|source| source.source_id == "dwg-12d5f1b6")
        .expect("normalized approved source");
    let json = serde_json::to_value(normalized).expect("serialize normalized manifest");

    assert_eq!(json["source_id"], "dwg-12d5f1b6");
    assert_eq!(json["approval_decision"], "approved");
    assert_eq!(
        json["converted_path"],
        r"C:\normalized\dwg-12d5f1b6\主橋塔.dxf"
    );
    assert!(json.get("copy_cad_file").is_none());
}

#[test]
fn phase1f_publish_viewer_html_has_three_bbox_toggles_and_metadata_fields() {
    let html = render_publish_viewer_html();

    assert!(html.contains("approved only"));
    assert!(html.contains("rejected bbox"));
    assert!(html.contains("needs review bbox"));
    assert!(html.contains("approvedToggle"));
    assert!(html.contains("rejectedToggle"));
    assert!(html.contains("needsReviewToggle"));
    assert!(html.contains("sources_manifest.json"));
    assert!(html.contains("debug_overlays.json"));
    assert!(html.contains("source_id"));
    assert!(html.contains("approval_decision"));
    assert!(html.contains("duplicate_of"));
    assert!(html.contains("Cesium-1.141 missing"));
    assert!(!html.contains("const outlines"));
}

#[test]
fn phase1f_publish_viewer_uses_embedded_manifests_for_file_mode() {
    let manifest = phase1f_project_manifest();
    let approvals = phase1f_approval_manifests();
    let skeleton = build_publish_skeleton(&manifest, &approvals, &BTreeMap::new());

    let html = render_publish_viewer_html_with_data(Some(&skeleton));

    assert!(html.contains("embeddedSourcesManifest"));
    assert!(html.contains("embeddedDebugOverlays"));
    assert!(html.contains("readEmbeddedJson"));
    assert!(html.contains("location.protocol === \"file:\""));
    assert!(html.contains("dwg-12d5f1b6"));
    assert!(html.contains("dwg-850173d8"));
}

#[test]
fn phase1f_publish_viewer_disables_default_network_imagery() {
    let html = render_publish_viewer_html();

    assert!(html.contains("baseLayer: false"));
    assert!(html.contains("imageryProvider: false"));
    assert!(html.contains("baseLayerPicker: false"));
    assert!(html.contains("showRenderLoopErrors: false"));
    assert!(html.contains("scene.renderError.addEventListener"));
    assert!(!html.contains("baseLayerPicker: true"));
}

#[test]
fn phase1f_publish_viewer_adds_emap5_wmts_context_layer() {
    let html = render_publish_viewer_html();

    assert!(html.contains("createEmap5WmtsProvider"));
    assert!(html.contains("wmts.nlsc.gov.tw/wmts/EMAP5/default/GoogleMapsCompatible/{z}/{y}/{x}"));
    assert!(html.contains("viewer.imageryLayers.addImageryProvider"));
    assert!(html.contains("EMAP5 WMTS"));
    assert!(html.contains("provider.errorEvent.addEventListener"));
}

#[test]
fn phase1g_spatial_qa_manifest_keeps_runtime_gate_and_debug_layers_separate() {
    let manifest = phase1f_project_manifest();
    let approvals = phase1f_approval_manifests();
    let review = phase1g_review_report();
    let duplicate_pair = phase1g_duplicate_pair();
    let outliers = vec![phase1g_outlier_report()];

    let qa =
        build_spatial_qa_manifest(&manifest, &review, &approvals, &[duplicate_pair], &outliers);

    assert_eq!(qa.publish_runtime_source_ids, vec!["dwg-12d5f1b6"]);
    assert!(
        qa.debug_overlay_source_ids
            .contains(&"dwg-850173d8".to_string())
    );
    assert!(
        qa.debug_overlay_source_ids
            .contains(&"dwg-dd37eec7".to_string())
    );
    assert!(
        !qa.publish_runtime_source_ids
            .contains(&"dwg-850173d8".to_string())
    );

    let rejected = qa
        .sources
        .iter()
        .find(|source| source.source_id == "dwg-850173d8")
        .expect("rejected source in spatial QA");
    assert_eq!(rejected.approval_decision, "rejected");
    assert_eq!(
        rejected.duplicate_of.as_deref(),
        Some("djb-m-su-dwg-0c82de78")
    );
    assert_eq!(rejected.top_layers[0].name, "_CIVIL_CONSTRUCTION");
    assert_eq!(rejected.geometry_types[0].name, "LINESTRING");
}

#[test]
fn phase1g_spatial_qa_manifest_includes_aoi_duplicate_and_outlier_locations() {
    let manifest = phase1f_project_manifest();
    let approvals = phase1f_approval_manifests();
    let review = phase1g_review_report();
    let qa = build_spatial_qa_manifest(
        &manifest,
        &review,
        &approvals,
        &[phase1g_duplicate_pair()],
        &[phase1g_outlier_report()],
    );

    assert_eq!(qa.aoi.epsg, 3826);
    assert_eq!(
        qa.aoi.epsg3826_bbox,
        [120_000.0, 2_400_000.0, 360_000.0, 2_800_000.0]
    );
    assert_eq!(qa.aoi.wgs84_polygon.len(), 5);
    assert!(qa.aoi.wgs84_bbox[0] > 119.0);
    assert!(qa.aoi.wgs84_bbox[2] < 123.0);

    let pair = &qa.duplicate_pairs[0];
    assert_eq!(pair.retain_source_id, "djb-m-su-dwg-0c82de78");
    assert_eq!(pair.reject_source_id, "dwg-850173d8");
    assert!(pair.source_a_percentile_bbox_wgs84.is_some());
    assert!(pair.source_b_percentile_bbox_wgs84.is_some());

    let outlier = &qa.outliers[0];
    assert_eq!(outlier.source_id, "dwg-dd37eec7");
    assert_eq!(outlier.fid, 81);
    assert_eq!(outlier.layer, "A-WALL-CONC");
    assert!(outlier.center_wgs84.is_some());
}

#[test]
fn phase1g_publish_viewer_has_spatial_qa_interaction_hooks() {
    let skeleton = build_publish_skeleton(
        &phase1f_project_manifest(),
        &phase1f_approval_manifests(),
        &BTreeMap::new(),
    );
    let qa = build_spatial_qa_manifest(
        &phase1f_project_manifest(),
        &phase1g_review_report(),
        &phase1f_approval_manifests(),
        &[phase1g_duplicate_pair()],
        &[phase1g_outlier_report()],
    );

    let html = render_publish_viewer_html_with_data_and_spatial(Some(&skeleton), Some(&qa));

    assert!(html.contains("spatial_qa_manifest.json"));
    assert!(html.contains("embeddedSpatialQaManifest"));
    assert!(html.contains("detailPanel"));
    assert!(html.contains("rawBboxToggle"));
    assert!(html.contains("percentileBboxToggle"));
    assert!(html.contains("aoiToggle"));
    assert!(html.contains("outlierToggle"));
    assert!(html.contains("duplicateCompareToggle"));
    assert!(html.contains("showSourceDetail"));
    assert!(html.contains("showOutlierDetail"));
    assert!(html.contains("Cesium.ScreenSpaceEventHandler"));
}

#[test]
fn phase1g_review_report_links_spatial_qa_manifest() {
    let summary = render_spatial_qa_review_summary(
        "publish/spatial_qa_manifest.json",
        &SpatialQaAoi::epsg3826_default().expect("aoi"),
        8,
        1,
        20,
    );

    assert!(summary.contains("Phase 1G Spatial QA"));
    assert!(summary.contains("publish/spatial_qa_manifest.json"));
    assert!(summary.contains("AOI"));
    assert!(summary.contains("duplicate pair"));
    assert!(summary.contains("outlier marker"));
}

#[test]
fn phase1h_spatial_qa_manifest_adds_aoi_gap_and_bbox_inflation_metrics() {
    let qa = build_spatial_qa_manifest(
        &phase1f_project_manifest(),
        &phase1g_review_report(),
        &phase1f_approval_manifests(),
        &[phase1g_duplicate_pair()],
        &[phase1g_outlier_report()],
    );

    let approved = qa
        .sources
        .iter()
        .find(|source| source.source_id == "dwg-12d5f1b6")
        .expect("approved source");
    assert_eq!(approved.aoi_status, "inside_aoi");
    assert_eq!(approved.aoi_gap_m, Some([0.0, 0.0, 0.0, 0.0]));
    assert!(approved.bbox_inflation_ratio.expect("inflation ratio") > 1.0);

    let rejected = qa
        .sources
        .iter()
        .find(|source| source.source_id == "dwg-850173d8")
        .expect("rejected source");
    assert_eq!(rejected.aoi_status, "outside_aoi");
    let gap = rejected.aoi_gap_m.expect("aoi gap");
    assert!(
        gap[0] > 2_000_000.0,
        "west gap should explain far-away bbox"
    );
    assert!(gap[3] > 900_000.0, "north gap should explain AOI overflow");
}

#[test]
fn phase1h_publish_viewer_has_review_navigation_and_drilldown_helpers() {
    let skeleton = build_publish_skeleton(
        &phase1f_project_manifest(),
        &phase1f_approval_manifests(),
        &BTreeMap::new(),
    );
    let qa = build_spatial_qa_manifest(
        &phase1f_project_manifest(),
        &phase1g_review_report(),
        &phase1f_approval_manifests(),
        &[phase1g_duplicate_pair()],
        &[phase1g_outlier_report()],
    );

    let html = render_publish_viewer_html_with_data_and_spatial(Some(&skeleton), Some(&qa));

    assert!(html.contains("sourceListPanel"));
    assert!(html.contains("qaSearch"));
    assert!(html.contains("renderSourceList"));
    assert!(html.contains("zoomToSource"));
    assert!(html.contains("showDuplicateDetail"));
    assert!(html.contains("showOutlierList"));
    assert!(html.contains("aoi_gap_m"));
    assert!(html.contains("bbox_inflation_ratio"));
}

#[test]
fn phase1h_runtime_manifest_is_approved_only_and_declares_minimal_metadata_fields() {
    let runtime_manifest = build_runtime_manifest(
        &phase1f_project_manifest(),
        &phase1f_approval_manifests(),
        &[RuntimeSourceBuildSummary {
            source_id: "dwg-12d5f1b6".to_string(),
            feature_count: 1_314,
            source_vertex_count: 692_642,
            bbox_percentile: Some([292106.8, 2785254.6, -4.8, 292180.2, 2785518.2, 186.0]),
            origin_epsg3826: [292143.5, 2785386.4, 90.6],
            origin_wgs84: [121.428, 25.16, 90.6],
            model_matrix: [
                1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
            ],
        }],
    )
    .expect("build runtime manifest");

    assert_eq!(runtime_manifest.runtime_version, 1);
    assert_eq!(runtime_manifest.approved_source_count, 1);
    assert_eq!(runtime_manifest.sources.len(), 1);
    assert_eq!(runtime_manifest.sources[0].source_id, "dwg-12d5f1b6");
    assert_eq!(
        runtime_manifest.sources[0].geometry_path,
        "runtime/dwg-12d5f1b6/"
    );
    assert_eq!(runtime_manifest.sources[0].feature_count, 1_314);
    assert_eq!(runtime_manifest.sources[0].vertex_count, 692_642);
    assert_eq!(
        runtime_manifest.sources[0].runtime_metadata_fields,
        RUNTIME_METADATA_FIELDS
            .iter()
            .map(|field| field.to_string())
            .collect::<Vec<_>>()
    );
    assert!(
        runtime_manifest
            .sources
            .iter()
            .all(|source| source.source_id != "dwg-850173d8")
    );
    assert!(
        runtime_manifest
            .sources
            .iter()
            .all(|source| source.source_id != "dwg-dd37eec7")
    );
    assert!(
        runtime_manifest
            .sources
            .iter()
            .all(|source| source.source_id != "djb-m-su-ifc-21833332")
    );
}

#[test]
fn phase1h_runtime_metadata_allows_only_minimal_fields_and_rejects_forbidden_payloads() {
    let payload = RuntimeMetadataPayload {
        source_id: "dwg-12d5f1b6".to_string(),
        features: vec![RuntimeFeatureMetadata {
            feature_id: 7,
            source_id: "dwg-12d5f1b6".to_string(),
            explode_group_key: "layer:電梯軌道".to_string(),
            ifc_type: "POLYHEDRALSURFACE".to_string(),
            material_id: "default".to_string(),
        }],
    };
    let value = serde_json::to_value(&payload).expect("metadata json");

    validate_runtime_metadata_fields(&value).expect("minimal metadata accepted");
    assert!(value.to_string().contains("layer:電梯軌道"));
    assert!(!value.to_string().contains("psets_json"));
    assert!(!value.to_string().contains("cad_hierarchy"));

    let forbidden = serde_json::json!({
        "source_id": "dwg-12d5f1b6",
        "features": [{
            "feature_id": 7,
            "source_id": "dwg-12d5f1b6",
            "explode_group_key": "layer:電梯軌道",
            "ifc_type": "POLYHEDRALSURFACE",
            "material_id": "default",
            "psets_json": "{}"
        }]
    });

    assert!(validate_runtime_metadata_fields(&forbidden).is_err());
}

#[test]
fn phase1h_entity_bbox_proxy_builds_non_empty_glb_with_batch_ids_and_pick_index() {
    let output = build_runtime_proxy_glb(
        "dwg-12d5f1b6",
        [292143.5, 2785386.4, 90.6],
        [121.428, 25.16, 90.6],
        &[
            RuntimeFeatureGeometry {
                feature_id: 10,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "電梯軌道".to_string(),
                geometry_type: "POLYHEDRALSURFACE".to_string(),
                material_id: "default".to_string(),
                bbox: [292140.0, 2785380.0, 90.0, 292141.0, 2785381.0, 91.0],
            },
            RuntimeFeatureGeometry {
                feature_id: 11,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "退化bbox".to_string(),
                geometry_type: "POINT".to_string(),
                material_id: "default".to_string(),
                bbox: [292142.0, 2785382.0, 90.0, 292142.0, 2785382.0, 90.0],
            },
        ],
    )
    .expect("build runtime proxy");

    assert_eq!(&output.glb[0..4], b"glTF");
    assert_eq!(output.metadata.features.len(), 2);
    assert_eq!(output.metadata.features[0].feature_id, 10);
    assert_eq!(
        output.metadata.features[0].explode_group_key,
        "layer:電梯軌道"
    );
    assert_eq!(output.mesh.triangle_count(), 24);
    assert_eq!(output.mesh.batch_ids[0], 0);
    assert!(output.mesh.batch_ids.iter().any(|batch_id| *batch_id == 1));
    assert_eq!(output.pick_index.features.len(), 2);
    assert!(
        output.pick_index.features[1]
            .dimensions
            .iter()
            .all(|value| *value >= 0.25)
    );
}

#[test]
fn phase1h_runtime_budget_counts_geometry_file_and_metadata_size() {
    let report = build_runtime_budget_report(vec![
        ifc_to_3dtiles::runtime_metadata::RuntimeBudgetSource {
            source_id: "dwg-12d5f1b6".to_string(),
            triangle_count: 15_768,
            vertex_count: 47_304,
            runtime_metadata_bytes: 192_000,
            bbox_volume: 1_234_567.0,
            geometry_file_size: 4_200_000,
        },
    ]);

    assert_eq!(report.runtime_version, 1);
    assert_eq!(report.sources.len(), 1);
    assert_eq!(report.sources[0].source_id, "dwg-12d5f1b6");
    assert_eq!(report.sources[0].triangle_count, 15_768);
    assert_eq!(report.sources[0].geometry_file_size, 4_200_000);
}

#[test]
fn phase1gc_runtime_budget_report_records_spatial_pick_index_status() {
    let report = build_runtime_budget_report_with_pick_index(
        vec![ifc_to_3dtiles::runtime_metadata::RuntimeBudgetSource {
            source_id: "dwg-12d5f1b6".to_string(),
            triangle_count: 15_768,
            vertex_count: 47_304,
            runtime_metadata_bytes: 192_000,
            bbox_volume: 1_234_567.0,
            geometry_file_size: 4_200_000,
        }],
        1_314,
        vec!["feature 9 missing bbox".to_string()],
    );

    assert!(report.pick_index_generated);
    assert_eq!(report.pick_index_feature_count, 1_314);
    assert_eq!(report.pick_index_warnings.len(), 1);
    let json = serde_json::to_string(&report).expect("runtime budget json");
    assert!(json.contains("\"pickIndexGenerated\""));
    assert!(json.contains("\"pickIndexFeatureCount\""));
    assert!(json.contains("\"pickIndexWarnings\""));
}

#[test]
fn phase1h_publish_viewer_has_runtime_geometry_toggle_and_pick_handlers() {
    let html = render_publish_viewer_html();

    assert!(html.contains("approved geometry"));
    assert!(html.contains("approvedGeometryToggle"));
    assert!(html.contains("runtime_manifest.json"));
    assert!(html.contains("runtime_pick.json"));
    assert!(html.contains("loadRuntimeGeometry"));
    assert!(html.contains("showRuntimeFeatureDetail"));
    assert!(html.contains("runtimeDebug"));
    assert!(html.contains("feature_id"));
    assert!(html.contains("explode_group_key"));
    assert!(html.contains("ifc_type"));
    assert!(html.contains("material_id"));
}

#[test]
fn phase1gd_publish_viewer_loads_spatial_pick_index_and_has_hybrid_pick_hooks() {
    let html = render_publish_viewer_html();

    assert!(html.contains("spatial_pick_index.json"));
    assert!(html.contains("loadSpatialPickIndex"));
    assert!(html.contains("nearestSpatialPickFeature"));
    assert!(html.contains("showSpatialPickFeatureDetail"));
    assert!(html.contains("drawSpatialPickBbox"));
    assert!(html.contains("pickSource = spatial_pick_index"));
    assert!(html.contains("pickSource = miss"));
    assert!(html.contains("SceneTransforms"));
}

#[test]
fn phase1gd_publish_viewer_keeps_cesium_pick_first_priority() {
    let html = render_publish_viewer_html();
    let cesium_pick_index = html
        .find("viewer.scene.pick(movement.position)")
        .expect("cesium pick");
    let fallback_index = html
        .find("nearestSpatialPickFeature")
        .expect("fallback pick");

    assert!(cesium_pick_index < fallback_index);
    assert!(html.contains("pickSource = cesium_pick"));
}

#[test]
fn phase1ge_publish_viewer_has_pick_accuracy_debug_controls() {
    let html = render_publish_viewer_html();

    assert!(html.contains("pickDebugPanel"));
    assert!(html.contains("pickThresholdSelect"));
    assert!(html.contains("showPickBboxToggle"));
    assert!(html.contains("showCandidateCentersToggle"));
    assert!(html.contains("candidatePreviewList"));
    assert!(html.contains("renderPickDebugPanel"));
    assert!(html.contains("rankSpatialPickCandidates"));
    assert!(html.contains("drawCandidateCenters"));
    assert!(html.contains("click x/y"));
    assert!(html.contains("threshold px"));
    assert!(html.contains("candidate count"));
}

#[test]
fn phase1ge_js_pick_accuracy_test_script_exists() {
    let script = std::fs::read_to_string("tools/test_phase1g_pick_accuracy.js")
        .expect("Phase 1G-E JS test script");

    assert!(script.contains("nearest candidate sorting"));
    assert!(script.contains("threshold miss"));
    assert!(script.contains("threshold hit"));
    assert!(script.contains("invalid center skipped"));
}

#[test]
fn phase1gf_publish_viewer_has_ray_bbox_pick_hooks_and_debug_fields() {
    let html = render_publish_viewer_html();

    assert!(html.contains("spatial_pick_index_ray"));
    assert!(html.contains("spatialRayPickFeature"));
    assert!(html.contains("rayIntersectsAabb"));
    assert!(html.contains("rankSpatialRayHits"));
    assert!(html.contains("viewer.camera.getPickRay"));
    assert!(html.contains("ray hit count"));
    assert!(html.contains("ray hit distance"));
    assert!(html.contains("fallback method"));
}

#[test]
fn phase1gf_js_pick_accuracy_tests_cover_ray_bbox_cases() {
    let script = std::fs::read_to_string("tools/test_phase1g_pick_accuracy.js")
        .expect("Phase 1G-F JS test script");

    assert!(script.contains("ray intersects bbox"));
    assert!(script.contains("ray misses bbox"));
    assert!(script.contains("nearest ray hit wins"));
    assert!(script.contains("ray miss falls back to nearest center"));
    assert!(script.contains("invalid bbox skipped"));
}

#[test]
fn phase1gg_publish_viewer_has_visual_explainability_controls_and_states() {
    let html = render_publish_viewer_html();

    assert!(html.contains("visualLegend"));
    assert!(html.contains("QA source bbox"));
    assert!(html.contains("picked bbox"));
    assert!(html.contains("ray candidate"));
    assert!(html.contains("nearest candidate"));
    assert!(html.contains("rejected bbox"));
    assert!(html.contains("needs review bbox"));
    assert!(html.contains("showPickLabelsToggle"));
    assert!(html.contains("visualSelection"));
    assert!(html.contains("interactionSelection"));
    assert!(html.contains("bboxVisualSource"));
    assert!(html.contains("sourceQaBboxStyle"));
    assert!(html.contains("selectedPickBboxStyle"));
    assert!(html.contains("candidateBboxStyle"));
    assert!(html.contains("aoiBboxStyle"));
    assert!(html.contains("hoverSourceBbox"));
    assert!(html.contains("hoverCandidateBbox"));
    assert!(html.contains("formatPickLabelText"));
}

#[test]
fn phase1gg_js_pick_accuracy_tests_cover_visual_explainability() {
    let script = std::fs::read_to_string("tools/test_phase1g_pick_accuracy.js")
        .expect("Phase 1G-G JS test script");

    assert!(script.contains("hover source sets highlight state"));
    assert!(script.contains("selected pick overrides hover style"));
    assert!(script.contains("miss keeps source QA visual state"));
    assert!(script.contains("label text generated correctly"));
}

#[test]
fn phase1gh_publish_viewer_has_spatial_grid_index_controls_and_debug_fields() {
    let html = render_publish_viewer_html();

    assert!(html.contains("pickIndexModeToggle"));
    assert!(html.contains("buildSpatialPickGridIndex"));
    assert!(html.contains("querySpatialPickGridForNearest"));
    assert!(html.contains("querySpatialPickGridForRay"));
    assert!(html.contains("spatialPickCandidatesForNearest"));
    assert!(html.contains("spatialPickCandidatesForRay"));
    assert!(html.contains("pickIndexMode"));
    assert!(html.contains("candidatePrefilterCount"));
    assert!(html.contains("finalCandidateCount"));
    assert!(html.contains("pickTimeMs"));
}

#[test]
fn phase1gh_js_pick_accuracy_tests_cover_spatial_grid_index() {
    let script = std::fs::read_to_string("tools/test_phase1g_pick_accuracy.js")
        .expect("Phase 1G-H JS test script");

    assert!(script.contains("grid build count matches feature count"));
    assert!(script.contains("grid query returns nearby candidates"));
    assert!(script.contains("grid invalid falls back to full scan"));
    assert!(script.contains("grid result remains same as full scan"));
}

#[test]
fn phase1gi_verify_script_generates_runtime_qa_report_and_summary() {
    let script =
        std::fs::read_to_string("tools/verify_index_page.ps1").expect("verify_index_page.ps1");

    assert!(script.contains("runtime_qa_report.json"));
    assert!(script.contains("spatialPickFeatureCount"));
    assert!(script.contains("gridIndexEnabled"));
    assert!(script.contains("gridCellCount"));
    assert!(script.contains("pickIndexMode"));
    assert!(script.contains("sampleRayPickPass"));
    assert!(script.contains("sampleNearestPickPass"));
    assert!(script.contains("sampleMissPass"));
    assert!(script.contains("averagePickTimeMs"));
    assert!(script.contains("maxPickTimeMs"));
    assert!(script.contains("ManualChecklist"));
    assert!(script.contains("source hover highlight"));
    assert!(script.contains("candidate hover highlight"));
    assert!(script.contains("selected bbox label"));
    assert!(script.contains("pick miss state"));
    assert!(script.contains("grid/full_scan toggle"));
    assert!(script.contains("Runtime QA summary"));
}

#[test]
fn phase1gi_js_pick_accuracy_tests_cover_runtime_qa_report() {
    let script = std::fs::read_to_string("tools/test_phase1g_pick_accuracy.js")
        .expect("Phase 1G-I JS test script");

    assert!(script.contains("runtime QA report includes required fields"));
    assert!(script.contains("runtime QA report fails invalid bbox"));
    assert!(script.contains("runtime QA report records pass fail samples"));
}

#[test]
fn phase1j_publish_viewer_has_source_qa_decision_workflow() {
    let html = render_publish_viewer_html();

    assert!(html.contains("source_qa_decisions.json"));
    assert!(html.contains("exportSourceDecisionsBtn"));
    assert!(html.contains("buildSourceQaDecisionsExport"));
    assert!(html.contains("exportSourceQaDecisions"));
    assert!(html.contains("setSourceQaDecision"));
    assert!(html.contains("sourceReviewerNote"));
    assert!(html.contains("data-decision-action=\"approve\""));
    assert!(html.contains("data-decision-action=\"reject\""));
    assert!(html.contains("data-decision-action=\"needs_review\""));
    assert!(html.contains("data-decision-action=\"alternative_route\""));
    assert!(html.contains("reviewerNote"));
    assert!(html.contains("timestamp"));
    assert!(html.contains("bbox availability"));
    assert!(html.contains("AOI relation"));
}

#[test]
fn phase1j_verify_script_reports_source_decision_counts() {
    let script =
        std::fs::read_to_string("tools/verify_index_page.ps1").expect("verify_index_page.ps1");

    assert!(script.contains("source_qa_decisions.json"));
    assert!(script.contains("Get-SourceQaDecisionCounts"));
    assert!(script.contains("approvedCount"));
    assert!(script.contains("rejectedCount"));
    assert!(script.contains("needsReviewCount"));
    assert!(script.contains("alternativeRouteCount"));
}

#[test]
fn phase1j_js_pick_accuracy_tests_cover_source_decision_export() {
    let script = std::fs::read_to_string("tools/test_phase1g_pick_accuracy.js")
        .expect("Phase 1G-J JS test script");

    assert!(script.contains("source QA decision export preserves required fields"));
    assert!(script.contains("source QA decision counts decisions"));
    assert!(script.contains("runtime QA report includes decision counts"));
}

#[test]
fn phase1k_preview_mesh_builds_line_and_surface_geometry() {
    let output = build_minimal_geometry_preview(
        "dwg-12d5f1b6",
        [292100.0, 2785200.0, 0.0],
        [121.42, 25.15, 0.0],
        [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
        &[
            GeometryPreviewFeature {
                feature_id: 1,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "0".to_string(),
                geometry_type: "LINESTRING".to_string(),
                bbox: [292100.0, 2785200.0, 10.0, 292110.0, 2785200.0, 10.0],
            },
            GeometryPreviewFeature {
                feature_id: 2,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "PireA".to_string(),
                geometry_type: "POLYHEDRALSURFACE".to_string(),
                bbox: [292120.0, 2785210.0, 0.0, 292130.0, 2785220.0, 30.0],
            },
        ],
    )
    .expect("minimal preview");

    assert_eq!(&output.glb[0..4], b"glTF");
    assert!(output.mesh.triangle_count() > 0);
    assert_eq!(output.report.feature_count, 2);
    assert_eq!(output.report.line_feature_count, 1);
    assert_eq!(output.report.surface_feature_count, 1);
    assert_eq!(output.report.source_count, 1);
}

#[test]
fn phase1k_geometry_preview_tileset_references_tile_glb() {
    let tileset = build_geometry_preview_tileset_json(
        [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 100.0, 200.0, 300.0, 1.0,
        ],
        [0.0, 0.0, 0.0, 20.0, 10.0, 6.0],
    );
    let json = serde_json::to_string(&tileset).expect("tileset json");

    assert!(json.contains("\"version\":\"1.1\""));
    assert!(json.contains("\"uri\":\"tile.glb\""));
    assert!(json.contains("\"geometricError\":0"));
}

#[test]
fn phase1k_publish_viewer_has_minimal_geometry_preview_toggle() {
    let html = render_publish_viewer_html();

    assert!(html.contains("geometryPreviewToggle"));
    assert!(html.contains("geometry_preview/geometry_publish_report.json"));
    assert!(html.contains("geometry_preview/tileset.json"));
    assert!(html.contains("loadGeometryPreview"));
    assert!(html.contains("minimal geometry preview"));
}

#[test]
fn phase1k_cli_and_script_expose_geometry_preview_publish() {
    let main_rs = std::fs::read_to_string("src/main.rs").expect("main.rs");
    let script =
        std::fs::read_to_string("tools/run_phase1k_geometry_preview.ps1").unwrap_or_default();

    assert!(main_rs.contains("GeometryPreview"));
    assert!(main_rs.contains("geometry-preview"));
    assert!(script.contains("geometry-preview"));
    assert!(script.contains("geometry_publish_report.json"));
}

#[test]
fn phase1k_fix_diagnostic_report_classifies_line_bbox_and_bbox_mismatch() {
    let report = build_geometry_diagnostic_report(
        3826,
        [292100.0, 2785200.0, 0.0],
        [121.42, 25.15, 0.0],
        [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
        [292100.0, 2785200.0, 0.0, 292130.0, 2785220.0, 30.0],
        &[
            GeometryPreviewFeature {
                feature_id: 1,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "A-LINE".to_string(),
                geometry_type: "LINESTRING".to_string(),
                bbox: [292100.0, 2785200.0, 10.0, 292110.0, 2785200.0, 10.0],
            },
            GeometryPreviewFeature {
                feature_id: 2,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "Pier".to_string(),
                geometry_type: "POLYHEDRALSURFACE".to_string(),
                bbox: [292120.0, 2785210.0, 0.0, 292130.0, 2785220.0, 30.0],
            },
        ],
    )
    .expect("geometry diagnostic report");

    assert_eq!(report.feature_count, 2);
    assert_eq!(report.bad_feature_count, 0);
    assert_eq!(report.bbox_mismatch_count, 0);
    assert_eq!(report.category_counts.get("none"), Some(&2));
    assert_eq!(report.features[0].vertex_count, 36);
    assert_eq!(report.features[0].triangle_count, 12);
    assert!(!report.features[0].bbox_tolerance_exceeded);
    assert_eq!(report.features[0].cleanup_action, "inflate_for_debug_only");
    assert_eq!(report.features[0].problem_category, "none");
    assert_eq!(report.features[1].problem_category, "none");
}

#[test]
fn phase1k_fix_diagnostic_report_serializes_required_fields() {
    let report = build_geometry_diagnostic_report(
        3826,
        [292100.0, 2785200.0, 0.0],
        [121.42, 25.15, 0.0],
        [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
        [292100.0, 2785200.0, 0.0, 292130.0, 2785220.0, 30.0],
        &[GeometryPreviewFeature {
            feature_id: 7,
            source_id: "dwg-12d5f1b6".to_string(),
            layer: "Pier".to_string(),
            geometry_type: "POLYHEDRALSURFACE".to_string(),
            bbox: [292120.0, 2785210.0, 0.0, 292130.0, 2785220.0, 30.0],
        }],
    )
    .expect("geometry diagnostic report");
    let json = serde_json::to_string(&report).expect("diagnostic json");

    assert!(json.contains("\"diagnosticVersion\":1"));
    assert!(json.contains("\"vertexCount\":36"));
    assert!(json.contains("\"triangleCount\":12"));
    assert!(json.contains("\"hasNaN\""));
    assert!(json.contains("\"hasDegenerateTriangles\""));
    assert!(json.contains("\"normalStatus\""));
    assert!(json.contains("\"transformStatus\""));
    assert!(json.contains("\"bboxCenterDistance\""));
    assert!(json.contains("\"bboxSizeRatio\""));
    assert!(json.contains("\"problemCategory\""));
}

#[test]
fn phase1k_fix_publish_viewer_has_bad_geometry_triage_toggles() {
    let html = render_publish_viewer_html();

    assert!(html.contains("badGeometryOnlyToggle"));
    assert!(html.contains("bboxMismatchToggle"));
    assert!(html.contains("outlierGeometryToggle"));
    assert!(html.contains("geometry_diagnostic_report.json"));
    assert!(html.contains("loadGeometryDiagnosticReport"));
    assert!(html.contains("refreshGeometryDiagnosticOverlay"));
    assert!(html.contains("showGeometryDiagnosticDetail"));
}

#[test]
fn phase1k_fix_script_mentions_diagnostic_report() {
    let script =
        std::fs::read_to_string("tools/run_phase1k_geometry_preview.ps1").unwrap_or_default();

    assert!(script.contains("geometry_diagnostic_report.json"));
}

#[test]
fn phase1l_geometry_diagnostic_report_includes_extended_metrics() {
    let report = build_geometry_diagnostic_report(
        3826,
        [292100.0, 2785200.0, 0.0],
        [121.42, 25.15, 0.0],
        [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
        [292100.0, 2785200.0, 0.0, 292130.0, 2785220.0, 30.0],
        &[
            GeometryPreviewFeature {
                feature_id: 1,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "A-LINE".to_string(),
                geometry_type: "LINESTRING".to_string(),
                bbox: [292100.0, 2785200.0, 10.0, 292110.0, 2785200.0, 10.0],
            },
            GeometryPreviewFeature {
                feature_id: 2,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "Pier".to_string(),
                geometry_type: "POLYHEDRALSURFACE".to_string(),
                bbox: [292120.0, 2785210.0, 0.0, 292130.0, 2785220.0, 30.0],
            },
        ],
    )
    .expect("geometry diagnostic report");
    let line = &report.features[0];
    let json = serde_json::to_string(&report).expect("diagnostic json");

    assert!(line.diagonal_length > 10.0);
    assert!(!line.has_infinite);
    assert_eq!(line.degenerate_triangle_count, 0);
    assert_eq!(line.zero_area_triangle_count, 0);
    assert!(line.duplicate_vertex_ratio >= 0.0);
    assert!(line.bbox_overlap_ratio > 0.0);
    assert_eq!(line.mismatch_level, "none");
    assert!(line.distance_from_scene_center > 0.0);
    assert!(line.size_percentile >= 0.0 && line.size_percentile <= 100.0);
    assert!(line.triangle_density > 0.0);
    assert!(line.abnormal_aspect_ratio >= 1.0);
    assert_eq!(line.cleanup_action, "inflate_for_debug_only");
    assert!(
        line.problem_flags
            .iter()
            .any(|flag| flag == "debug_inflated")
    );
    assert!(json.contains("\"diagonalLength\""));
    assert!(json.contains("\"bboxOverlapRatio\""));
    assert!(json.contains("\"mismatchLevel\""));
    assert!(json.contains("\"distanceFromSceneCenter\""));
    assert!(json.contains("\"triangleDensity\""));
    assert!(json.contains("\"severityScore\""));
}

#[test]
fn phase1l_geometry_diagnostic_report_is_written_at_publish_root() {
    let source = std::fs::read_to_string("src/geometry_preview.rs").expect("geometry preview rs");

    assert!(source.contains("output.join(\"geometry_diagnostic_report.json\")"));
    assert!(source.contains("preview_dir.join(\"geometry_diagnostic_report.json\")"));
}

#[test]
fn phase1l_publish_viewer_has_geometry_diagnostic_filters_and_compare_overlay() {
    let html = render_publish_viewer_html();

    assert!(html.contains("nanGeometryToggle"));
    assert!(html.contains("hugeBboxToggle"));
    assert!(html.contains("tinyBboxToggle"));
    assert!(html.contains("degenerateGeometryToggle"));
    assert!(html.contains("transformMismatchToggle"));
    assert!(html.contains("severityHeatToggle"));
    assert!(html.contains("geometry_diagnostic_report.json"));
    assert!(html.contains("diagnosticSeverityColor"));
    assert!(html.contains("drawDiagnosticPickBboxCompare"));
}

#[test]
fn phase1l_verify_script_reports_geometry_diagnostic_counts() {
    let script =
        std::fs::read_to_string("tools/verify_index_page.ps1").expect("verify_index_page.ps1");

    assert!(script.contains("geometry_diagnostic_report.json"));
    assert!(script.contains("badGeometryCount"));
    assert!(script.contains("bboxMismatchCount"));
    assert!(script.contains("NaNGeometryCount"));
    assert!(script.contains("outlierGeometryCount"));
}

#[test]
fn phase1m_transform_diff_report_classifies_tiny_bbox_and_far_away() {
    let diagnostic = build_geometry_diagnostic_report(
        3826,
        [292100.0, 2785200.0, 0.0],
        [121.42, 25.15, 0.0],
        [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
        [292100.0, 2785200.0, 0.0, 292130.0, 2785220.0, 30.0],
        &[
            GeometryPreviewFeature {
                feature_id: 1,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "A-LINE".to_string(),
                geometry_type: "LINESTRING".to_string(),
                bbox: [292100.0, 2785200.0, 10.0, 292110.0, 2785200.0, 10.0],
            },
            GeometryPreviewFeature {
                feature_id: 2,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "Pier".to_string(),
                geometry_type: "POLYHEDRALSURFACE".to_string(),
                bbox: [292120.0, 2785210.0, 0.0, 292130.0, 2785220.0, 30.0],
            },
            GeometryPreviewFeature {
                feature_id: 3,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "FarAway".to_string(),
                geometry_type: "POLYHEDRALSURFACE".to_string(),
                bbox: [293500.0, 2786900.0, 0.0, 293520.0, 2786920.0, 20.0],
            },
        ],
    )
    .expect("diagnostic report");
    let diff = build_geometry_transform_diff_report(&diagnostic).expect("transform diff");

    assert_eq!(diff.transform_diff_feature_count, 1);
    assert_eq!(diff.mismatch_feature_count, 0);
    assert_eq!(diff.far_away_feature_count, 1);
    assert_eq!(diff.far_away_feature_ids, vec![3]);
    assert_eq!(
        diff.possible_cause_histogram.get("source_offset_missing"),
        Some(&1)
    );
    let far = diff
        .features
        .iter()
        .find(|feature| feature.feature_id == 3)
        .expect("far away diff");
    assert!(far.nearest_normal_feature_distance.unwrap() > 1000.0);
    assert!(far.source_offset_candidate.unwrap()[0].abs() > 1000.0);
}

#[test]
fn phase1m_transform_diff_report_serializes_required_fields() {
    let diagnostic = build_geometry_diagnostic_report(
        3826,
        [292100.0, 2785200.0, 0.0],
        [121.42, 25.15, 0.0],
        [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
        [292100.0, 2785200.0, 0.0, 292130.0, 2785220.0, 30.0],
        &[GeometryPreviewFeature {
            feature_id: 9,
            source_id: "dwg-12d5f1b6".to_string(),
            layer: "FarAway".to_string(),
            geometry_type: "POLYHEDRALSURFACE".to_string(),
            bbox: [293500.0, 2786900.0, 0.0, 293520.0, 2786920.0, 20.0],
        }],
    )
    .expect("diagnostic report");
    let diff = build_geometry_transform_diff_report(&diagnostic).expect("transform diff");
    let json = serde_json::to_string(&diff).expect("diff json");

    assert!(json.contains("\"geometryTransformDiffReport\""));
    assert!(json.contains("\"geometryBBox\""));
    assert!(json.contains("\"pickBBox\""));
    assert!(json.contains("\"centerDelta\""));
    assert!(json.contains("\"sizeRatioXYZ\""));
    assert!(json.contains("\"diagonalRatio\""));
    assert!(json.contains("\"overlapRatio\""));
    assert!(json.contains("\"possibleCause\""));
}

#[test]
fn phase1m_writer_and_verify_script_report_transform_diff_summary() {
    let source = std::fs::read_to_string("src/geometry_preview.rs").expect("geometry preview rs");
    let script =
        std::fs::read_to_string("tools/verify_index_page.ps1").expect("verify_index_page.ps1");

    assert!(source.contains("geometry_transform_diff_report.json"));
    assert!(script.contains("geometry_transform_diff_report.json"));
    assert!(script.contains("transformDiffFeatureCount"));
    assert!(script.contains("possibleCauseHistogram"));
    assert!(script.contains("farAwayFeatureIds"));
}

#[test]
fn phase1n_preview_cleanup_skips_tiny_noise_and_keeps_debug_markers() {
    let output = build_minimal_geometry_preview(
        "*",
        [292100.0, 2785200.0, 0.0],
        [121.42, 25.15, 0.0],
        [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
        &[
            GeometryPreviewFeature {
                feature_id: 1,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "0".to_string(),
                geometry_type: "LINESTRING".to_string(),
                bbox: [292100.0, 2785200.0, 10.0, 292100.01, 2785200.01, 10.0],
            },
            GeometryPreviewFeature {
                feature_id: 2,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "Anchor".to_string(),
                geometry_type: "POLYHEDRALSURFACE".to_string(),
                bbox: [292101.0, 2785201.0, 10.0, 292101.001, 2785201.001, 10.0],
            },
            GeometryPreviewFeature {
                feature_id: 3,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "Cable".to_string(),
                geometry_type: "LINESTRING".to_string(),
                bbox: [292110.0, 2785202.0, 10.0, 292130.0, 2785202.0, 10.0],
            },
        ],
    )
    .expect("cleanup preview");

    assert_eq!(output.report.feature_count, 3);
    assert_eq!(output.report.skipped_tiny_feature_count, 1);
    assert_eq!(output.report.debug_marker_count, 1);
    assert_eq!(output.report.degenerate_skipped_count, 1);
    assert!(output.report.debug_inflated_feature_count >= 1);
    assert_eq!(output.mesh.triangle_count(), 60);
}

#[test]
fn phase1n_diagnostics_ignore_intentional_debug_inflation_as_transform_mismatch() {
    let diagnostic = build_geometry_diagnostic_report(
        3826,
        [292100.0, 2785200.0, 0.0],
        [121.42, 25.15, 0.0],
        [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
        [292090.0, 2785190.0, 0.0, 292140.0, 2785210.0, 20.0],
        &[
            GeometryPreviewFeature {
                feature_id: 1,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "0".to_string(),
                geometry_type: "LINESTRING".to_string(),
                bbox: [292100.0, 2785200.0, 10.0, 292100.01, 2785200.01, 10.0],
            },
            GeometryPreviewFeature {
                feature_id: 2,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "Anchor".to_string(),
                geometry_type: "POLYHEDRALSURFACE".to_string(),
                bbox: [292101.0, 2785201.0, 10.0, 292101.001, 2785201.001, 10.0],
            },
            GeometryPreviewFeature {
                feature_id: 3,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "Cable".to_string(),
                geometry_type: "LINESTRING".to_string(),
                bbox: [292110.0, 2785202.0, 10.0, 292130.0, 2785202.0, 10.0],
            },
        ],
    )
    .expect("diagnostic report");
    let diff = build_geometry_transform_diff_report(&diagnostic).expect("transform diff");

    assert_eq!(diagnostic.bbox_mismatch_count, 0);
    assert_eq!(diagnostic.outlier_geometry_count, 0);
    assert_eq!(diff.transform_diff_feature_count, 0);
    assert_eq!(diagnostic.features[0].cleanup_action, "skip");
    assert_eq!(
        diagnostic.features[1].cleanup_action,
        "keep_as_point_marker"
    );
    assert_eq!(
        diagnostic.features[2].cleanup_action,
        "inflate_for_debug_only"
    );
    assert!(
        diagnostic.features[2]
            .problem_flags
            .iter()
            .any(|flag| flag == "debug_inflated")
    );
}

#[test]
fn phase1n_reports_expose_cleanup_counts() {
    let source = std::fs::read_to_string("src/geometry_preview.rs").expect("geometry preview rs");

    assert!(source.contains("skipped_tiny_feature_count"));
    assert!(source.contains("debug_marker_count"));
    assert!(source.contains("degenerate_skipped_count"));
    assert!(source.contains("cleanup_action"));
}

#[test]
fn phase2a_preview_report_counts_visual_categories_and_quality_settings() {
    let output = build_minimal_geometry_preview(
        "*",
        [292100.0, 2785200.0, 0.0],
        [121.42, 25.15, 0.0],
        [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
        &[
            GeometryPreviewFeature {
                feature_id: 1,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "A-WALL".to_string(),
                geometry_type: "POLYHEDRALSURFACE".to_string(),
                bbox: [292100.0, 2785200.0, 0.0, 292110.0, 2785210.0, 4.0],
            },
            GeometryPreviewFeature {
                feature_id: 2,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "Cable-Line".to_string(),
                geometry_type: "LINESTRING".to_string(),
                bbox: [292100.0, 2785200.0, 8.0, 292130.0, 2785200.0, 8.0],
            },
            GeometryPreviewFeature {
                feature_id: 3,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "Anno-Text".to_string(),
                geometry_type: "POLYHEDRALSURFACE".to_string(),
                bbox: [292105.0, 2785205.0, 2.0, 292108.0, 2785208.0, 3.0],
            },
        ],
    )
    .expect("visual preview");

    assert_eq!(output.report.visual_category_counts.get("wall"), Some(&1));
    assert_eq!(
        output.report.visual_category_counts.get("linework"),
        Some(&1)
    );
    assert_eq!(
        output.report.visual_category_counts.get("annotation"),
        Some(&1)
    );
    assert!(output.report.line_width_exaggeration >= 1.0);
    assert!(output.report.surface_shading_mode.contains("hybrid"));
    assert!(output.report.surface_shading_mode.contains("category"));
    assert!(output.report.double_side_debug_available);
}

#[test]
fn phase2a_preview_mesh_uses_category_specific_colors() {
    let output = build_minimal_geometry_preview(
        "*",
        [0.0, 0.0, 0.0],
        [121.42, 25.15, 0.0],
        [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
        &[
            GeometryPreviewFeature {
                feature_id: 1,
                source_id: "s".to_string(),
                layer: "A-WALL".to_string(),
                geometry_type: "POLYHEDRALSURFACE".to_string(),
                bbox: [0.0, 0.0, 0.0, 4.0, 4.0, 3.0],
            },
            GeometryPreviewFeature {
                feature_id: 2,
                source_id: "s".to_string(),
                layer: "Cable-Line".to_string(),
                geometry_type: "LINESTRING".to_string(),
                bbox: [10.0, 0.0, 0.0, 20.0, 0.0, 0.0],
            },
        ],
    )
    .expect("preview colors");

    let first_color = output.mesh.colors[0];
    let second_feature_color = output.mesh.colors[36];
    assert_ne!(first_color, second_feature_color);
}

#[test]
fn phase2a_publish_viewer_has_visual_quality_controls_and_stats() {
    let html = render_publish_viewer_html();

    assert!(html.contains("visualPreviewPanel"));
    assert!(html.contains("previewSurfacesToggle"));
    assert!(html.contains("previewLinesToggle"));
    assert!(html.contains("previewMarkersToggle"));
    assert!(html.contains("previewQaBboxToggle"));
    assert!(html.contains("previewPickOverlayToggle"));
    assert!(html.contains("doubleSideDebugToggle"));
    assert!(html.contains("updateGeometryPreviewStats"));
    assert!(html.contains("visual_category_counts"));
}

#[test]
fn phase2a_screenshot_baseline_scripts_exist_and_write_expected_artifacts() {
    let ps1 =
        std::fs::read_to_string("tools/run_phase2a_preview_screenshot.ps1").unwrap_or_default();
    let mjs = std::fs::read_to_string("tools/phase2a_preview_screenshot.mjs").unwrap_or_default();

    assert!(ps1.contains("phase2a_preview_screenshot.mjs"));
    assert!(ps1.contains("phase2a_preview.png"));
    assert!(ps1.contains("phase2a_visual_report.json"));
    assert!(mjs.contains("phase2a_preview.png"));
    assert!(mjs.contains("phase2a_visual_report.json"));
    assert!(mjs.contains("geometryPreviewToggle"));
}

#[test]
fn phase2b_semantic_classification_uses_strict_and_suggested_tracks() {
    let rules = SemanticRulesConfig::from_json_str(
        r#"{
          "version": 99,
          "rules": [
            {
              "id": "fixture.pipe.strict",
              "category": "pipe",
              "level": "strict",
              "strict_keywords": ["FixtureTube"],
              "suggested_keywords": [],
              "layer_regex": [],
              "source_regex": [],
              "geometry_types": [],
              "confidence": 0.93
            },
            {
              "id": "fixture.track.suggested",
              "category": "beam",
              "level": "suggested",
              "strict_keywords": [],
              "suggested_keywords": ["FixtureTrack"],
              "layer_regex": [],
              "source_regex": [],
              "geometry_types": [],
              "confidence": 0.75
            },
            {
              "id": "fixture.embedded.aspect",
              "category": "slab",
              "level": "suggested",
              "strict_keywords": [],
              "suggested_keywords": ["FixtureEmbed"],
              "layer_regex": [],
              "source_regex": [],
              "geometry_types": [],
              "confidence": 0.65,
              "aspect_hint": "bbox"
            },
            {
              "id": "fixture.typo-pier.suggested",
              "category": "column",
              "level": "suggested",
              "strict_keywords": [],
              "suggested_keywords": ["FixtureTypoPier"],
              "layer_regex": [],
              "source_regex": [],
              "geometry_types": [],
              "confidence": 0.60
            }
          ]
        }"#,
        "test_semantic_rules.json",
    )
    .expect("semantic rules fixture");
    let diagnostic = build_geometry_diagnostic_report_with_semantic_rules(
        3826,
        [292100.0, 2785200.0, 0.0],
        [121.42, 25.15, 0.0],
        [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
        [292100.0, 2785200.0, 0.0, 292170.0, 2785260.0, 40.0],
        &[
            GeometryPreviewFeature {
                feature_id: 1,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "FixtureTube".to_string(),
                geometry_type: "POLYHEDRALSURFACE".to_string(),
                bbox: [292100.0, 2785200.0, 0.0, 292110.0, 2785210.0, 4.0],
            },
            GeometryPreviewFeature {
                feature_id: 2,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "FixtureTrack".to_string(),
                geometry_type: "POLYHEDRALSURFACE".to_string(),
                bbox: [292115.0, 2785200.0, 8.0, 292155.0, 2785201.0, 9.0],
            },
            GeometryPreviewFeature {
                feature_id: 3,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "FixtureEmbed".to_string(),
                geometry_type: "POLYHEDRALSURFACE".to_string(),
                bbox: [292100.0, 2785220.0, 4.0, 292110.0, 2785230.0, 4.2],
            },
            GeometryPreviewFeature {
                feature_id: 4,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "FixtureTypoPier".to_string(),
                geometry_type: "POLYHEDRALSURFACE".to_string(),
                bbox: [292120.0, 2785220.0, 0.0, 292124.0, 2785224.0, 25.0],
            },
            GeometryPreviewFeature {
                feature_id: 5,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "0".to_string(),
                geometry_type: "LINESTRING".to_string(),
                bbox: [292130.0, 2785220.0, 2.0, 292160.0, 2785220.0, 2.0],
            },
            GeometryPreviewFeature {
                feature_id: 6,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "Anchor".to_string(),
                geometry_type: "POLYHEDRALSURFACE".to_string(),
                bbox: [292161.0, 2785221.0, 2.0, 292161.001, 2785221.001, 2.0],
            },
        ],
        &rules,
    )
    .expect("semantic diagnostic");

    let by_id = |id| {
        diagnostic
            .features
            .iter()
            .find(|feature| feature.feature_id == id)
            .expect("feature")
    };
    assert_eq!(by_id(1).strict_category, "pipe");
    assert_eq!(by_id(1).suggested_category, "pipe");
    assert!(by_id(1).strict_confidence >= 0.85);
    assert_eq!(by_id(1).matched_rule_id, "fixture.pipe.strict");
    assert_eq!(by_id(2).strict_category, "unknown");
    assert_eq!(by_id(2).suggested_category, "beam");
    assert_eq!(by_id(2).matched_rule_id, "fixture.track.suggested");
    assert!(by_id(2).inference_reason.contains("FixtureTrack"));
    assert_eq!(by_id(3).suggested_category, "slab");
    assert!(by_id(3).inference_reason.contains("flat_plate"));
    assert_eq!(by_id(4).suggested_category, "column");
    assert_eq!(by_id(5).strict_category, "linework");
    assert_eq!(by_id(6).strict_category, "marker");
    assert_eq!(by_id(6).suggested_category, "marker");
}

#[test]
fn phase2b_publish_report_exposes_semantic_coverage_and_confidence_histogram() {
    let rules = SemanticRulesConfig::from_json_str(
        r#"{
          "version": 42,
          "rules": [
            {
              "id": "fixture.pipe.strict",
              "category": "pipe",
              "level": "strict",
              "strict_keywords": ["FixtureTube"],
              "suggested_keywords": [],
              "layer_regex": [],
              "source_regex": [],
              "geometry_types": [],
              "confidence": 0.93
            },
            {
              "id": "fixture.track.suggested",
              "category": "beam",
              "level": "suggested",
              "strict_keywords": [],
              "suggested_keywords": ["FixtureTrack"],
              "layer_regex": [],
              "source_regex": [],
              "geometry_types": [],
              "confidence": 0.75
            }
          ]
        }"#,
        "test_semantic_rules.json",
    )
    .expect("semantic rules fixture");
    let output = build_minimal_geometry_preview_with_semantic_rules(
        "*",
        [292100.0, 2785200.0, 0.0],
        [121.42, 25.15, 0.0],
        [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
        &[
            GeometryPreviewFeature {
                feature_id: 1,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "FixtureTrack".to_string(),
                geometry_type: "POLYHEDRALSURFACE".to_string(),
                bbox: [292100.0, 2785200.0, 8.0, 292140.0, 2785201.0, 9.0],
            },
            GeometryPreviewFeature {
                feature_id: 2,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "FixtureTube".to_string(),
                geometry_type: "POLYHEDRALSURFACE".to_string(),
                bbox: [292100.0, 2785210.0, 0.0, 292110.0, 2785220.0, 4.0],
            },
            GeometryPreviewFeature {
                feature_id: 3,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "unknown layer".to_string(),
                geometry_type: "POLYHEDRALSURFACE".to_string(),
                bbox: [292120.0, 2785210.0, 0.0, 292125.0, 2785215.0, 5.0],
            },
        ],
        &rules,
    )
    .expect("semantic report");

    assert_eq!(output.report.strict_category_counts.get("pipe"), Some(&1));
    assert_eq!(
        output.report.suggested_category_counts.get("beam"),
        Some(&1)
    );
    assert!(output.report.suggested_unknown_ratio < output.report.strict_unknown_ratio);
    assert!(output.report.suggested_semantic_coverage > output.report.strict_semantic_coverage);
    assert!(
        output
            .report
            .category_confidence_histogram
            .contains_key("suggested_medium")
    );
    assert_eq!(
        output.report.visual_category_counts,
        output.report.suggested_category_counts
    );
    assert_eq!(
        output.report.semantic_rules_source,
        "test_semantic_rules.json"
    );
    assert_eq!(output.report.semantic_rules_version, 42);
}

#[test]
fn phase2b_semantic_rules_are_configurable_not_project_hardcoded() {
    let source = std::fs::read_to_string("src/geometry_preview.rs").expect("geometry preview rs");
    for forbidden in ["電梯軌道", "預埋件", "PireA", "Steel Box", "固定座"] {
        assert!(
            !source.contains(forbidden),
            "production semantic logic must not hardcode project layer name: {forbidden}"
        );
    }

    let default_rules =
        std::fs::read_to_string("config/semantic_rules.default.json").expect("default rules");
    assert!(default_rules.contains("\"version\""));
    assert!(default_rules.contains("\"rules\""));
    assert!(default_rules.contains("\"strict_keywords\""));
    assert!(default_rules.contains("\"suggested_keywords\""));
    assert!(default_rules.contains("\"layer_regex\""));
    assert!(default_rules.contains("\"source_regex\""));
    assert!(default_rules.contains("\"geometry_types\""));
}

#[test]
fn phase2b_guardrail_blocks_project_terms_in_production_rust() {
    let script = std::fs::read_to_string("tools/check_semantic_guardrail.ps1")
        .expect("semantic guardrail script");
    let verify =
        std::fs::read_to_string("tools/verify_index_page.ps1").expect("verify_index_page.ps1");

    assert!(script.contains("src/**/*.rs"));
    assert!(script.contains("淡江"));
    assert!(script.contains("主橋"));
    assert!(script.contains("管理中心"));
    assert!(script.contains("電梯"));
    assert!(script.contains("監測"));
    assert!(script.contains("P130"));
    assert!(script.contains("semantic_rules.local.json"));
    assert!(verify.contains("check_semantic_guardrail.ps1"));

    for forbidden in ["淡江", "主橋", "管理中心", "電梯", "監測", "P130"] {
        for entry in walkdir_like("src") {
            if entry.ends_with(".rs") {
                let text = std::fs::read_to_string(&entry).expect("read rust source");
                assert!(
                    !text.contains(forbidden),
                    "production Rust code contains project-specific term {forbidden} in {entry}"
                );
            }
        }
    }
}

#[test]
fn phase2b_publish_viewer_has_semantic_legend_filter_and_suggested_default() {
    let html = render_publish_viewer_html();

    assert!(html.contains("semanticLegend"));
    assert!(html.contains("semanticCategoryFilter"));
    assert!(html.contains("semanticModeSelect"));
    assert!(html.contains("suggestedCategory"));
    assert!(html.contains("strictCategory"));
    assert!(html.contains("suggested_unknown_ratio"));
    assert!(html.contains("strict_unknown_ratio"));
}

#[test]
fn phase2c_high_confidence_surface_wkt_uses_real_geometry() {
    let rules = SemanticRulesConfig::from_json_str(
        r#"{
          "version": 7,
          "source": "phase2c_fixture_rules.json",
          "rules": [
            {
              "id": "fixture.surface.strict",
              "category": "slab",
              "level": "strict",
              "strict_keywords": ["FixtureSurface"],
              "suggested_keywords": [],
              "layer_regex": [],
              "source_regex": [],
              "geometry_types": ["POLYGON"],
              "confidence": 0.95
            }
          ]
        }"#,
        "phase2c_fixture_rules.json",
    )
    .expect("rules");
    let mut options = GeometryPreviewBuildOptions::default();
    assert_eq!(options.line_width_mode, PreviewLineWidthMode::Wide);
    assert_eq!(options.material_mode, PreviewMaterialMode::Category);
    options.geometry_wkt_cache.insert(
        ("s".to_string(), 10),
        "POLYGON Z ((0 0 0, 4 0 0, 4 3 0, 0 3 0, 0 0 0))".to_string(),
    );

    let output = build_hybrid_geometry_preview_with_semantic_rules(
        "*",
        [0.0, 0.0, 0.0],
        [121.42, 25.15, 0.0],
        [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
        &[GeometryPreviewFeature {
            feature_id: 10,
            source_id: "s".to_string(),
            layer: "FixtureSurface".to_string(),
            geometry_type: "POLYGON".to_string(),
            bbox: [0.0, 0.0, 0.0, 4.0, 3.0, 0.0],
        }],
        &rules,
        &options,
    )
    .expect("hybrid surface");

    assert_eq!(output.report.real_geometry_feature_count, 1);
    assert_eq!(output.report.proxy_feature_count, 0);
    assert_eq!(
        output
            .report
            .real_geometry_reason_counts
            .get("high_confidence_surface_wkt"),
        Some(&1)
    );
    assert_eq!(output.report.normal_fixed_count, 2);
    assert_eq!(output.mesh.triangle_count(), 2);
    assert!(
        output
            .mesh
            .normals
            .iter()
            .all(|normal| normal.iter().all(|value| value.is_finite()))
    );
}

#[test]
fn phase2c_high_confidence_line_wkt_uses_thick_real_line() {
    let mut options = GeometryPreviewBuildOptions::default();
    options.geometry_wkt_cache.insert(
        ("s".to_string(), 11),
        "LINESTRING Z (0 0 0, 8 0 0)".to_string(),
    );

    let output = build_hybrid_geometry_preview_with_semantic_rules(
        "*",
        [0.0, 0.0, 0.0],
        [121.42, 25.15, 0.0],
        [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
        &[GeometryPreviewFeature {
            feature_id: 11,
            source_id: "s".to_string(),
            layer: "FixtureLine".to_string(),
            geometry_type: "LINESTRING".to_string(),
            bbox: [0.0, 0.0, 0.0, 8.0, 0.0, 0.0],
        }],
        &SemanticRulesConfig::from_json_str(r#"{"version":1,"rules":[]}"#, "phase2c_empty.json")
            .expect("rules"),
        &options,
    )
    .expect("hybrid line");

    assert_eq!(output.report.real_geometry_feature_count, 1);
    assert_eq!(output.report.proxy_feature_count, 0);
    assert_eq!(output.report.linework_category_count, 1);
    assert_eq!(
        output
            .report
            .real_geometry_reason_counts
            .get("high_confidence_linework_wkt"),
        Some(&1)
    );
    assert!(output.mesh.triangle_count() >= 12);
    assert!(output.report.line_width_exaggeration > 1.0);
}

#[test]
fn phase2c_unknown_or_missing_wkt_falls_back_to_proxy() {
    let output = build_hybrid_geometry_preview_with_semantic_rules(
        "*",
        [0.0, 0.0, 0.0],
        [121.42, 25.15, 0.0],
        [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
        &[GeometryPreviewFeature {
            feature_id: 12,
            source_id: "s".to_string(),
            layer: "UnknownFixture".to_string(),
            geometry_type: "POLYGON".to_string(),
            bbox: [0.0, 0.0, 0.0, 4.0, 3.0, 0.0],
        }],
        &SemanticRulesConfig::from_json_str(r#"{"version":1,"rules":[]}"#, "phase2c_empty.json")
            .expect("rules"),
        &GeometryPreviewBuildOptions::default(),
    )
    .expect("proxy fallback");

    assert_eq!(output.report.real_geometry_feature_count, 0);
    assert_eq!(output.report.proxy_feature_count, 1);
    assert_eq!(
        output.report.proxy_reason_counts.get("missing_wkt"),
        Some(&1)
    );
    assert_eq!(output.mesh.triangle_count(), 12);
}

#[test]
fn phase2c_report_serializes_fidelity_fields_and_semantic_disclaimer() {
    let output = build_minimal_geometry_preview(
        "*",
        [0.0, 0.0, 0.0],
        [121.42, 25.15, 0.0],
        [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
        &[GeometryPreviewFeature {
            feature_id: 13,
            source_id: "s".to_string(),
            layer: "0".to_string(),
            geometry_type: "POLYGON".to_string(),
            bbox: [0.0, 0.0, 0.0, 1.0, 1.0, 0.0],
        }],
    )
    .expect("report");
    let json = serde_json::to_string(&output.report).expect("json");

    assert!(json.contains("\"proxyFeatureCount\""));
    assert!(json.contains("\"realGeometryFeatureCount\""));
    assert!(json.contains("\"proxyReasonCounts\""));
    assert!(json.contains("\"realGeometryReasonCounts\""));
    assert!(json.contains("\"normalFixedCount\""));
    assert!(json.contains("\"materialCategoryCounts\""));
    assert!(json.contains("\"semanticClassificationNote\""));
    assert!(json.contains("default rules suggested classification"));
}

#[test]
fn phase2c_preview_glb_omits_batchid_for_standalone_cesium_model() {
    let output = build_minimal_geometry_preview(
        "*",
        [0.0, 0.0, 0.0],
        [121.42, 25.15, 0.0],
        [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
        &[GeometryPreviewFeature {
            feature_id: 14,
            source_id: "s".to_string(),
            layer: "0".to_string(),
            geometry_type: "POLYGON".to_string(),
            bbox: [0.0, 0.0, 0.0, 1.0, 1.0, 0.0],
        }],
    )
    .expect("preview glb");
    let json_len = u32::from_le_bytes(output.glb[12..16].try_into().expect("json len")) as usize;
    let json_text = std::str::from_utf8(&output.glb[20..20 + json_len]).expect("json text");

    assert!(!json_text.contains("_BATCHID"));
}

#[test]
fn phase2c_viewer_has_fidelity_controls_and_report_entry() {
    let html = render_publish_viewer_html();

    assert!(html.contains("geometry_fidelity_report.json"));
    assert!(html.contains("lineWidthModeSelect"));
    assert!(html.contains("materialModeSelect"));
    assert!(html.contains("loadGeometryFidelityReport"));
    assert!(html.contains("loadGeometryPreviewTilesetFallback"));
    assert!(html.contains("geometryPreviewAssetPath"));
    assert!(html.contains("geometry_preview/${path}"));
    assert!(html.contains("proxyFeatureCount"));
    assert!(html.contains("realGeometryFeatureCount"));
    assert!(html.contains("semanticClassificationNote"));
}

#[test]
fn phase2c_viewer_uses_static_server_friendly_runtime_json_urls() {
    let html = render_publish_viewer_html();

    assert!(!html.contains("?t=${Date.now()}"));
    assert!(html.contains("Cesium.Resource.fetchJson({ url })"));
    assert!(html.contains("Cesium.Resource.fetchJson({ url: DATA_FILES.spatialPick })"));
}

#[test]
fn publish_viewer_uses_compact_qa_workstation_layout() {
    let html = render_publish_viewer_html();

    assert!(html.contains("toolbar-scroll"));
    assert!(html.contains("data-panel-toggle=\"sourceListPanel\""));
    assert!(html.contains("data-panel-toggle=\"detailPanel\""));
    assert!(html.contains("data-panel-toggle=\"pickDebugPanel\""));
    assert!(html.contains("data-panel-toggle=\"status\""));
    assert!(html.contains("detailPanelBody"));
    assert!(html.contains("panel-collapsed"));
    assert!(html.contains("setDetailPanel"));
    assert!(html.contains("togglePanelCollapsed"));
    assert!(html.contains("collapse panel"));
}

#[test]
fn phase1gc_spatial_pick_index_serializes_runtime_only_schema_with_local_bbox() {
    let index = build_spatial_pick_index(
        "local",
        &[SpatialPickSourceInput {
            source_id: "dwg-12d5f1b6".to_string(),
            origin_epsg3826: [100.0, 200.0, 0.0],
            origin_wgs84: [121.4, 25.1, 0.0],
            model_matrix: [
                1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
            ],
        }],
        &[SpatialPickFeatureInput {
            feature_id: 123,
            source_id: "dwg-12d5f1b6".to_string(),
            layer: "A-WALL".to_string(),
            name: Some("Wall 001".to_string()),
            category: "IfcWall".to_string(),
            bbox: Some([101.0, 202.0, 3.0, 111.0, 212.0, 13.0]),
            metadata_ref: SpatialPickMetadataRef {
                global_id: Some("g-001".to_string()),
                express_id: Some(123),
            },
        }],
    );

    assert_eq!(index.version, 1);
    assert_eq!(index.crs, "local");
    assert_eq!(index.sources.len(), 1);
    assert_eq!(index.features.len(), 1);
    assert_eq!(index.features[0].feature_id, 123);
    assert_eq!(index.features[0].source_id, "dwg-12d5f1b6");
    assert_eq!(index.features[0].layer, "A-WALL");
    assert_eq!(index.features[0].category, "IfcWall");
    assert_eq!(index.features[0].bbox, [1.0, 2.0, 3.0, 11.0, 12.0, 13.0]);
    assert_eq!(index.features[0].center, [6.0, 7.0, 8.0]);
    assert!(index.features[0].radius > 8.6 && index.features[0].radius < 8.7);
    let json = serde_json::to_string(&index).expect("spatial pick json");
    assert!(json.contains("\"featureId\""));
    assert!(json.contains("\"sourceId\""));
    assert!(json.contains("\"metadataRef\""));
    assert!(!json.contains("psets_json"));
}

#[test]
fn phase1gc_spatial_pick_index_skips_missing_bbox_and_records_warning() {
    let index = build_spatial_pick_index(
        "local",
        &[SpatialPickSourceInput {
            source_id: "dwg-12d5f1b6".to_string(),
            origin_epsg3826: [0.0, 0.0, 0.0],
            origin_wgs84: [121.4, 25.1, 0.0],
            model_matrix: [
                1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
            ],
        }],
        &[
            SpatialPickFeatureInput {
                feature_id: 7,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "A-WALL".to_string(),
                name: None,
                category: "POLYHEDRALSURFACE".to_string(),
                bbox: None,
                metadata_ref: SpatialPickMetadataRef::default(),
            },
            SpatialPickFeatureInput {
                feature_id: 8,
                source_id: "dwg-12d5f1b6".to_string(),
                layer: "A-WALL".to_string(),
                name: None,
                category: "POLYHEDRALSURFACE".to_string(),
                bbox: Some([3.0, 2.0, 1.0, 4.0, 5.0, 6.0]),
                metadata_ref: SpatialPickMetadataRef::default(),
            },
        ],
    );

    assert_eq!(index.features.len(), 1);
    assert_eq!(index.features[0].feature_id, 8);
    assert!(
        index
            .warnings
            .iter()
            .any(|warning| warning.contains("feature 7 missing bbox"))
    );
}

#[test]
fn phase1gc_spatial_pick_index_feature_count_matches_runtime_metadata_count() {
    let runtime_features = vec![
        RuntimeFeatureGeometry {
            feature_id: 10,
            source_id: "dwg-12d5f1b6".to_string(),
            layer: "電梯軌道".to_string(),
            geometry_type: "POLYHEDRALSURFACE".to_string(),
            material_id: "default".to_string(),
            bbox: [292140.0, 2785380.0, 90.0, 292141.0, 2785381.0, 91.0],
        },
        RuntimeFeatureGeometry {
            feature_id: 11,
            source_id: "dwg-12d5f1b6".to_string(),
            layer: "預埋件".to_string(),
            geometry_type: "GEOMETRYCOLLECTION".to_string(),
            material_id: "default".to_string(),
            bbox: [292142.0, 2785382.0, 90.0, 292143.0, 2785383.0, 91.0],
        },
    ];
    let runtime = build_runtime_proxy_glb(
        "dwg-12d5f1b6",
        [292143.5, 2785386.4, 90.6],
        [121.428, 25.16, 90.6],
        &runtime_features,
    )
    .expect("runtime proxy");
    let pick_features: Vec<_> = runtime_features
        .iter()
        .map(|feature| SpatialPickFeatureInput {
            feature_id: feature.feature_id,
            source_id: feature.source_id.clone(),
            layer: feature.layer.clone(),
            name: None,
            category: feature.geometry_type.clone(),
            bbox: Some(feature.bbox),
            metadata_ref: SpatialPickMetadataRef {
                global_id: None,
                express_id: Some(feature.feature_id),
            },
        })
        .collect();
    let index = build_spatial_pick_index(
        "local",
        &[SpatialPickSourceInput {
            source_id: "dwg-12d5f1b6".to_string(),
            origin_epsg3826: [292143.5, 2785386.4, 90.6],
            origin_wgs84: [121.428, 25.16, 90.6],
            model_matrix: [
                1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
            ],
        }],
        &pick_features,
    );

    assert_eq!(index.features.len(), runtime.metadata.features.len());
    assert!(index.features.iter().all(|feature| {
        feature.bbox[0] <= feature.bbox[3]
            && feature.bbox[1] <= feature.bbox[4]
            && feature.bbox[2] <= feature.bbox[5]
    }));
}

fn review_stats<const N: usize>(
    source_id: &str,
    percentile_bbox: [f64; 6],
    entity_count: u64,
    vertex_count: u64,
    layers: [(&str, u64); N],
) -> CadEntityStats {
    CadEntityStats {
        source_id: source_id.to_string(),
        entity_count,
        parsed_entity_count: entity_count,
        skipped_entity_count: 0,
        vertex_count,
        raw_bbox: percentile_bbox,
        percentile_bbox,
        z_range: (percentile_bbox[5] - percentile_bbox[2]).abs(),
        selected_scale: None,
        inspect_status: "quarantined".to_string(),
        layer_histogram: layers
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
        geometry_type_histogram: std::collections::BTreeMap::from([(
            "POLYHEDRALSURFACE".to_string(),
            entity_count,
        )]),
        fingerprint_hash: "hash".to_string(),
        warnings: vec![],
    }
}

fn monitor_stats() -> CadEntityStats {
    review_stats(
        "djb-m-su-dwg-0c82de78",
        [-2344516.9, 2784696.2, -40.2, 292398.9, 3730959.0, 169.78],
        24_640,
        2_696_555,
        [
            ("_CIVIL_CONSTRUCTION", 18_439),
            ("Cable", 755),
            ("STEEL", 576),
        ],
    )
}

fn main_bridge_stats() -> CadEntityStats {
    review_stats(
        "dwg-850173d8",
        [-2344516.9, 2784696.2, -16.4, 292398.9, 3730959.0, 166.39],
        24_077,
        2_677_659,
        [
            ("_CIVIL_CONSTRUCTION", 18_439),
            ("Cable", 755),
            ("STEEL", 576),
        ],
    )
}

fn assert_source(sources: &[ApprovalSourceDecision], source_id: &str) {
    assert!(
        sources.iter().any(|source| source.source_id == source_id),
        "missing source {source_id}"
    );
}

fn phase1f_project_manifest() -> ProjectManifest {
    ProjectManifest {
        project_id: "淡江大橋移交模型".to_string(),
        source_epsg: 3826,
        anchor_source_id: None,
        allowed_scales: vec![1000.0, 1.0, 0.1, 0.01, 0.001],
        sources: vec![
            phase1f_source(
                "dwg-12d5f1b6",
                "主橋塔",
                "主橋塔.dwg",
                SourceFormat::Dwg,
                SourceStatus::Approved,
                Some([292106.8, 2785254.6, -4.8, 292180.2, 2785518.2, 186.0]),
                Some(1.0),
            ),
            phase1f_source(
                "dwg-850173d8",
                "主橋",
                "主橋.dwg",
                SourceFormat::Dwg,
                SourceStatus::Quarantined,
                Some([-2344516.9, 2784696.2, -16.4, 292398.9, 3730959.0, 166.39]),
                None,
            ),
            phase1f_source(
                "dwg-dd37eec7",
                "管理中心_全",
                "管理中心_全.dwg",
                SourceFormat::Dwg,
                SourceStatus::Quarantined,
                Some([0.0, 0.0, 0.0, 292365795.4, 2785739723.5, 18109.8]),
                None,
            ),
            phase1f_source(
                "dgn-i-dgn-cd887b3a",
                "管理中心_全.dgn.i",
                "管理中心_全.dgn.i.dgn",
                SourceFormat::Dgn,
                SourceStatus::NeedsAlternativeRoute,
                None,
                None,
            ),
            phase1f_source(
                "djb-m-su-ifc-21833332",
                "DJB-M-SU-監測",
                "DJB-M-SU-監測.ifc",
                SourceFormat::Ifc,
                SourceStatus::PendingInspect,
                None,
                None,
            ),
        ],
    }
}

fn phase1f_source(
    id: &str,
    display_name: &str,
    original_file_name: &str,
    format: SourceFormat,
    status: SourceStatus,
    bbox: Option<[f64; 6]>,
    selected_scale: Option<f64>,
) -> SourceRecord {
    SourceRecord {
        id: id.to_string(),
        display_name: display_name.to_string(),
        original_file_name: original_file_name.to_string(),
        relative_path: PathBuf::from(original_file_name),
        path: PathBuf::from(r"C:\sample").join(original_file_name),
        format,
        status,
        original_size_bytes: 100,
        detected_crs: None,
        unit_scale_to_meter: selected_scale,
        anchor_distance_m: None,
        raw_bbox: bbox,
        percentile_bbox: bbox,
        transform: None,
        cad_metadata_path: None,
        fingerprint_hash: Some(format!("{id}-hash")),
        duplicate_candidates: vec![],
        inspect_status: Some(
            match status {
                SourceStatus::Approved => "approved",
                SourceStatus::Quarantined => "quarantined",
                SourceStatus::NeedsAlternativeRoute => "needs_alternative_route",
                SourceStatus::PendingInspect => "pending_inspect",
                SourceStatus::Converted => "converted",
                SourceStatus::Published => "published",
            }
            .to_string(),
        ),
        selected_scale,
        warnings: vec![],
    }
}

fn phase1f_approval_manifests() -> ifc_to_3dtiles::inspect_drilldown::ApprovalManifests {
    ifc_to_3dtiles::inspect_drilldown::ApprovalManifests {
        approved: ifc_to_3dtiles::inspect_drilldown::ApprovalManifest {
            generated_at: "test".to_string(),
            decision: "approved".to_string(),
            sources: vec![phase1f_decision(
                "dwg-12d5f1b6",
                "主橋塔.dwg",
                "dwg",
                "approved",
                "approved",
                "entity inspect approved with selected scale",
                None,
            )],
        },
        rejected: ifc_to_3dtiles::inspect_drilldown::ApprovalManifest {
            generated_at: "test".to_string(),
            decision: "rejected".to_string(),
            sources: vec![phase1f_decision(
                "dwg-850173d8",
                "主橋.dwg",
                "dwg",
                "quarantined",
                "rejected",
                "duplicate_candidate",
                Some("djb-m-su-dwg-0c82de78"),
            )],
        },
        needs_review: ifc_to_3dtiles::inspect_drilldown::ApprovalManifest {
            generated_at: "test".to_string(),
            decision: "needs_review".to_string(),
            sources: vec![
                phase1f_decision(
                    "dwg-dd37eec7",
                    "管理中心_全.dwg",
                    "dwg",
                    "quarantined",
                    "needs_review",
                    "requires human QA before publish",
                    None,
                ),
                phase1f_decision(
                    "dgn-i-dgn-cd887b3a",
                    "管理中心_全.dgn.i.dgn",
                    "dgn",
                    "needs_alternative_route",
                    "needs_review",
                    "DGN needs alternative route: ODA invalid group code",
                    None,
                ),
                phase1f_decision(
                    "djb-m-su-ifc-21833332",
                    "DJB-M-SU-監測.ifc",
                    "ifc",
                    "pending_inspect",
                    "needs_review",
                    "requires human QA before publish",
                    None,
                ),
            ],
        },
    }
}

fn phase1g_review_report() -> InspectReviewReport {
    InspectReviewReport {
        project_id: "淡江大橋移交模型".to_string(),
        generated_at: "test".to_string(),
        source_count: 3,
        sources: vec![
            phase1g_review_source(
                "dwg-12d5f1b6",
                "主橋塔.dwg",
                "approved",
                Some(1.0),
                Some([292040.0, 2784831.0, -28.8, 292192.0, 2785526.0, 199.8]),
                Some([292106.8, 2785254.6, -4.8, 292180.2, 2785518.2, 186.0]),
                vec![("電梯軌道", 854), ("預埋件", 192)],
                vec![("POLYHEDRALSURFACE", 941), ("LINESTRING", 35)],
            ),
            phase1g_review_source(
                "dwg-850173d8",
                "主橋.dwg",
                "quarantined",
                None,
                Some([-2344516.9, 0.0, -40.2, 296864.8, 3730959.0, 185.0]),
                Some([-2344516.9, 2784696.2, -16.4, 292398.9, 3730959.0, 166.3]),
                vec![("_CIVIL_CONSTRUCTION", 18439), ("鋼板", 2160)],
                vec![("LINESTRING", 18436), ("POLYHEDRALSURFACE", 3987)],
            )
            .with_duplicate("djb-m-su-dwg-0c82de78", "DJB-M-SU-監測.dwg", 0.98),
            phase1g_review_source(
                "dwg-dd37eec7",
                "管理中心_全.dwg",
                "quarantined",
                None,
                Some([0.0, 0.0, 0.0, 292402184.5, 2785751464.7, 18859.5]),
                Some([0.0, 0.0, 0.0, 292365795.4, 2785739723.5, 18109.8]),
                vec![("S-BEAM-CONC", 445), ("A-WALL-CONC", 295)],
                vec![("GEOMETRYCOLLECTION", 1234), ("POLYHEDRALSURFACE", 1080)],
            ),
        ],
    }
}

trait Phase1gReviewSourceExt {
    fn with_duplicate(
        self,
        source_id: &str,
        original_file_name: &str,
        score: f64,
    ) -> InspectReviewSource;
}

impl Phase1gReviewSourceExt for InspectReviewSource {
    fn with_duplicate(
        mut self,
        source_id: &str,
        original_file_name: &str,
        score: f64,
    ) -> InspectReviewSource {
        self.duplicate_candidates.push(InspectDuplicateCandidate {
            source_id: source_id.to_string(),
            original_file_name: original_file_name.to_string(),
            score,
        });
        self
    }
}

fn phase1g_review_source(
    source_id: &str,
    original_file_name: &str,
    inspect_status: &str,
    selected_scale: Option<f64>,
    raw_bbox: Option<[f64; 6]>,
    percentile_bbox: Option<[f64; 6]>,
    layers: Vec<(&str, u64)>,
    geometry_types: Vec<(&str, u64)>,
) -> InspectReviewSource {
    InspectReviewSource {
        source_id: source_id.to_string(),
        display_name: original_file_name.trim_end_matches(".dwg").to_string(),
        original_file_name: original_file_name.to_string(),
        format: "dwg".to_string(),
        inspect_status: inspect_status.to_string(),
        selected_scale,
        entity_count: layers.iter().map(|(_, count)| count).sum(),
        parsed_entity_count: layers.iter().map(|(_, count)| count).sum(),
        skipped_entity_count: 0,
        vertex_count: 1234,
        raw_bbox,
        percentile_bbox,
        z_range: percentile_bbox.map(|bbox| bbox[5] - bbox[2]),
        fingerprint_hash: Some(format!("{source_id}-hash")),
        layer_histogram: layers
            .into_iter()
            .map(|(name, count)| (name.to_string(), count))
            .collect(),
        geometry_type_histogram: geometry_types
            .into_iter()
            .map(|(name, count)| (name.to_string(), count))
            .collect(),
        warnings: if inspect_status == "quarantined" {
            vec!["source bounds outside AOI for all allowed scales".to_string()]
        } else {
            vec![]
        },
        quarantine_reasons: if inspect_status == "quarantined" {
            vec!["超出 AOI：P0.5/P99.5 bbox 在所有 allowed scales 下仍不可信".to_string()]
        } else {
            vec![]
        },
        duplicate_candidates: vec![],
    }
}

fn phase1g_duplicate_pair() -> DuplicatePairCompare {
    DuplicatePairCompare {
        source_a_id: "djb-m-su-dwg-0c82de78".to_string(),
        source_a_name: "DJB-M-SU-監測.dwg".to_string(),
        source_b_id: "dwg-850173d8".to_string(),
        source_b_name: "主橋.dwg".to_string(),
        score: 0.98,
        retain_source_id: "djb-m-su-dwg-0c82de78".to_string(),
        retain_source_name: "DJB-M-SU-監測.dwg".to_string(),
        reject_source_id: "dwg-850173d8".to_string(),
        reject_source_name: "主橋.dwg".to_string(),
        recommendation_reason: "高度重疊，保留監測主檔".to_string(),
        raw_bbox_a: [-2344516.9, 0.0, -40.2, 296864.8, 3730959.0, 199.9],
        raw_bbox_b: [-2344516.9, 0.0, -40.2, 296864.8, 3730959.0, 185.0],
        percentile_bbox_a: [-2344516.9, 2784696.2, -40.2, 292398.9, 3730959.0, 169.7],
        percentile_bbox_b: [-2344516.9, 2784696.2, -16.4, 292398.9, 3730959.0, 166.3],
        entity_count_a: 24640,
        entity_count_b: 24077,
        vertex_count_a: 2696555,
        vertex_count_b: 2677659,
        fingerprint_a: "2fd96381330ce9d8".to_string(),
        fingerprint_b: "72abdc4d59b61647".to_string(),
        layer_count_diff: BTreeMap::from([(
            "_CIVIL_CONSTRUCTION".to_string(),
            CountDiff {
                left: 18439,
                right: 18439,
                diff: 0,
            },
        )]),
        geometry_type_count_diff: BTreeMap::from([(
            "LINESTRING".to_string(),
            CountDiff {
                left: 18697,
                right: 18436,
                diff: 261,
            },
        )]),
    }
}

fn phase1g_outlier_report() -> EntityOutlierReport {
    EntityOutlierReport {
        source_id: "dwg-dd37eec7".to_string(),
        original_file_name: "管理中心_全.dwg".to_string(),
        entity_count: 2499,
        source_center: [292339665.0, 2785716887.0, 11285.0],
        outliers: vec![EntityOutlier {
            source_id: "dwg-dd37eec7".to_string(),
            fid: 81,
            layer: "A-WALL-CONC".to_string(),
            entity_handle: Some("2C955".to_string()),
            geometry_type: Some("POINT".to_string()),
            vertex_count: 1,
            bbox: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            reason: "far_from_source_center".to_string(),
            score: 2801014290.3,
            bbox_diagonal: 0.0,
            z_range: 0.0,
            distance_from_source_center: 2801014290.3,
            distance_from_aoi: 2402998.1,
        }],
        layer_outliers: vec![],
    }
}

fn phase1f_decision(
    source_id: &str,
    original_file_name: &str,
    format: &str,
    inspect_status: &str,
    decision: &str,
    reason: &str,
    duplicate_of: Option<&str>,
) -> ApprovalSourceDecision {
    ApprovalSourceDecision {
        source_id: source_id.to_string(),
        original_file_name: original_file_name.to_string(),
        format: format.to_string(),
        inspect_status: inspect_status.to_string(),
        decision: decision.to_string(),
        reason: reason.to_string(),
        duplicate_of: duplicate_of.map(str::to_string),
    }
}

fn walkdir_like(root: &str) -> Vec<String> {
    fn visit(path: &std::path::Path, out: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(path) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                visit(&path, out);
            } else {
                out.push(path.to_string_lossy().replace('\\', "/"));
            }
        }
    }

    let mut out = Vec::new();
    visit(std::path::Path::new(root), &mut out);
    out
}
