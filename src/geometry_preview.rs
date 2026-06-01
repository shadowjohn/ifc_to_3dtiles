use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    path::Path,
};

use anyhow::{Context, Result, bail, ensure};
use regex::Regex;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    cad_entity_inspect::scan_wkt_coordinates,
    crs::{enu_to_ecef_transform, project_to_wgs84},
    geometry::{Bounds, Mesh, Vec3},
    glb::build_glb_without_batch_ids,
    inspect_drilldown::{ApprovalManifest, ApprovalManifests},
    project::ProjectManifest,
};

const LINE_THICKNESS_M: f64 = 0.18;
const SURFACE_MIN_THICKNESS_M: f64 = 0.35;
const LINE_WIDTH_EXAGGERATION: f64 = 4.0;
const TINY_LINE_LENGTH_M: f64 = 0.5;
const TINY_SURFACE_AREA_M2: f64 = 0.05;
const DEBUG_MARKER_SIZE_M: f64 = 0.6;
const DIAGNOSTIC_CENTER_TOLERANCE_M: f64 = 0.5;
const DIAGNOSTIC_SIZE_RATIO_TOLERANCE: f64 = 10.0;
const DIAGNOSTIC_SOURCE_MARGIN_M: f64 = 50.0;
const DIAGNOSTIC_TINY_AXIS_M: f64 = 0.18;
const DIAGNOSTIC_HIGH_TRIANGLE_DENSITY: f64 = 10_000.0;

#[derive(Debug, Clone, PartialEq)]
pub struct GeometryPreviewFeature {
    pub feature_id: i64,
    pub source_id: String,
    pub layer: String,
    pub geometry_type: String,
    pub bbox: [f64; 6],
}

#[derive(Debug, Clone)]
pub struct GeometryPreviewBuildOutput {
    pub glb: Vec<u8>,
    pub mesh: Mesh,
    pub report: GeometryPublishReport,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewLineWidthMode {
    Wide,
    Thin,
}

impl PreviewLineWidthMode {
    fn as_str(self) -> &'static str {
        match self {
            Self::Wide => "wide",
            Self::Thin => "thin",
        }
    }

    fn multiplier(self) -> f64 {
        match self {
            Self::Wide => LINE_WIDTH_EXAGGERATION,
            Self::Thin => 1.0,
        }
    }
}

impl Default for PreviewLineWidthMode {
    fn default() -> Self {
        Self::Wide
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewMaterialMode {
    Category,
    Source,
    Plain,
}

impl PreviewMaterialMode {
    fn as_str(self) -> &'static str {
        match self {
            Self::Category => "category",
            Self::Source => "source",
            Self::Plain => "plain",
        }
    }
}

impl Default for PreviewMaterialMode {
    fn default() -> Self {
        Self::Category
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct GeometryPreviewBuildOptions {
    pub geometry_wkt_cache: BTreeMap<(String, i64), String>,
    pub line_width_mode: PreviewLineWidthMode,
    pub material_mode: PreviewMaterialMode,
}

impl Default for GeometryPreviewBuildOptions {
    fn default() -> Self {
        Self {
            geometry_wkt_cache: BTreeMap::new(),
            line_width_mode: PreviewLineWidthMode::Wide,
            material_mode: PreviewMaterialMode::Category,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeometryPreviewVariant {
    pub material_mode: String,
    pub line_width_mode: String,
    pub raw_glb_path: String,
    pub tile_glb_path: String,
    pub tileset_path: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeometryPublishReport {
    pub generated_at: String,
    pub preview_version: u32,
    pub source_count: usize,
    pub approved_source_ids: Vec<String>,
    pub feature_count: usize,
    pub line_feature_count: usize,
    pub surface_feature_count: usize,
    pub fallback_feature_count: usize,
    pub skipped_tiny_feature_count: usize,
    pub debug_marker_count: usize,
    pub degenerate_skipped_count: usize,
    pub debug_inflated_feature_count: usize,
    #[serde(rename = "proxyFeatureCount")]
    pub proxy_feature_count: usize,
    #[serde(rename = "realGeometryFeatureCount")]
    pub real_geometry_feature_count: usize,
    #[serde(rename = "proxyReasonCounts")]
    pub proxy_reason_counts: BTreeMap<String, usize>,
    #[serde(rename = "realGeometryReasonCounts")]
    pub real_geometry_reason_counts: BTreeMap<String, usize>,
    #[serde(rename = "skippedDegenerateCount")]
    pub skipped_degenerate_count: usize,
    #[serde(rename = "normalFixedCount")]
    pub normal_fixed_count: usize,
    #[serde(rename = "doubleSidedSurfaceCount")]
    pub double_sided_surface_count: usize,
    #[serde(rename = "materialCategoryCounts")]
    pub material_category_counts: BTreeMap<String, usize>,
    pub linework_category_count: usize,
    pub visual_category_counts: BTreeMap<String, usize>,
    pub strict_category_counts: BTreeMap<String, usize>,
    pub suggested_category_counts: BTreeMap<String, usize>,
    pub strict_semantic_coverage: f64,
    pub suggested_semantic_coverage: f64,
    pub strict_unknown_ratio: f64,
    pub suggested_unknown_ratio: f64,
    pub category_confidence_histogram: BTreeMap<String, usize>,
    #[serde(rename = "semanticRulesSource")]
    pub semantic_rules_source: String,
    #[serde(rename = "semanticRulesVersion")]
    pub semantic_rules_version: u32,
    pub semantic_matched_rule_counts: BTreeMap<String, usize>,
    pub line_width_exaggeration: f64,
    pub surface_shading_mode: String,
    pub double_side_debug_available: bool,
    pub vertex_count: usize,
    pub triangle_count: usize,
    pub origin_epsg3826: [f64; 3],
    pub origin_wgs84: [f64; 3],
    pub model_matrix: [f64; 16],
    pub local_bbox: [f64; 6],
    pub raw_glb_path: String,
    pub tile_glb_path: String,
    pub tileset_path: String,
    #[serde(rename = "previewVariants")]
    pub preview_variants: Vec<GeometryPreviewVariant>,
    pub geometry_file_size: u64,
    #[serde(rename = "semanticClassificationNote")]
    pub semantic_classification_note: String,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeometryFidelityReport {
    pub generated_at: String,
    pub fidelity_version: u32,
    pub proxy_feature_count: usize,
    pub real_geometry_feature_count: usize,
    pub proxy_reason_counts: BTreeMap<String, usize>,
    pub real_geometry_reason_counts: BTreeMap<String, usize>,
    pub line_feature_count: usize,
    pub surface_feature_count: usize,
    pub skipped_degenerate_count: usize,
    pub normal_fixed_count: usize,
    pub double_sided_surface_count: usize,
    pub material_category_counts: BTreeMap<String, usize>,
    pub preview_variants: Vec<GeometryPreviewVariant>,
    pub semantic_classification_note: String,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeometryDiagnosticReport {
    pub generated_at: String,
    pub diagnostic_version: u32,
    pub source_count: usize,
    pub feature_count: usize,
    pub bad_feature_count: usize,
    pub bbox_mismatch_count: usize,
    pub outlier_geometry_count: usize,
    pub category_counts: BTreeMap<String, usize>,
    pub semantic_rules_source: String,
    pub semantic_rules_version: u32,
    pub tolerances: GeometryDiagnosticTolerances,
    pub source_bbox: [f64; 6],
    pub source_bbox_wgs84: Option<[f64; 6]>,
    pub origin_epsg3826: [f64; 3],
    pub origin_wgs84: [f64; 3],
    pub model_matrix_finite: bool,
    pub features: Vec<GeometryDiagnosticFeature>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeometryDiagnosticTolerances {
    pub center_distance_m: f64,
    pub size_ratio: f64,
    pub source_margin_m: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeometryDiagnosticFeature {
    pub feature_id: i64,
    pub source_id: String,
    pub layer: String,
    pub category: String,
    pub strict_category: String,
    pub strict_confidence: f64,
    pub suggested_category: String,
    pub suggested_confidence: f64,
    pub matched_rule_id: String,
    pub inference_reason: String,
    pub cleanup_action: String,
    pub mesh_exported: bool,
    pub vertex_count: usize,
    pub triangle_count: usize,
    pub bbox: [f64; 6],
    pub pick_bbox: [f64; 6],
    pub bbox_wgs84: Option<[f64; 6]>,
    pub pick_bbox_wgs84: Option<[f64; 6]>,
    pub center: [f64; 3],
    pub center_wgs84: Option<[f64; 3]>,
    pub size: [f64; 3],
    pub diagonal_length: f64,
    #[serde(rename = "hasNaN")]
    pub has_nan: bool,
    pub has_infinite: bool,
    pub has_degenerate_triangles: bool,
    pub degenerate_triangle_count: usize,
    pub zero_area_triangle_count: usize,
    pub duplicate_vertex_ratio: f64,
    pub normal_status: String,
    pub transform_status: String,
    pub bbox_center_distance: f64,
    pub bbox_size_ratio: f64,
    pub bbox_overlap_ratio: f64,
    pub bbox_tolerance_exceeded: bool,
    pub mismatch_level: String,
    pub outlier_geometry: bool,
    pub distance_from_scene_center: f64,
    pub size_percentile: f64,
    pub triangle_density: f64,
    pub abnormal_aspect_ratio: f64,
    pub severity_score: f64,
    pub problem_category: String,
    pub problem_flags: Vec<String>,
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeometryTransformDiffReport {
    pub report_type: String,
    pub generated_at: String,
    pub report_version: u32,
    pub transform_diff_feature_count: usize,
    pub mismatch_feature_count: usize,
    pub far_away_feature_count: usize,
    pub possible_cause_histogram: BTreeMap<String, usize>,
    pub far_away_feature_ids: Vec<i64>,
    pub features: Vec<GeometryTransformDiffFeature>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeometryTransformDiffFeature {
    pub feature_id: i64,
    pub source: String,
    pub source_id: String,
    pub layer: String,
    pub category: String,
    #[serde(rename = "geometryBBox")]
    pub geometry_bbox: [f64; 6],
    #[serde(rename = "pickBBox")]
    pub pick_bbox: [f64; 6],
    pub geometry_center: [f64; 3],
    pub pick_center: [f64; 3],
    pub center_delta: [f64; 3],
    pub center_distance: f64,
    pub geometry_size: [f64; 3],
    pub pick_size: [f64; 3],
    #[serde(rename = "sizeRatioXYZ")]
    pub size_ratio_xyz: [f64; 3],
    pub diagonal_ratio: f64,
    pub overlap_ratio: f64,
    pub possible_cause: String,
    pub distance_from_scene_center: Option<f64>,
    pub nearest_normal_feature_distance: Option<f64>,
    pub source_offset_candidate: Option<[f64; 3]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PreviewKind {
    Line,
    Surface,
    Fallback,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PreviewCleanupAction {
    Skip,
    KeepAsPointMarker,
    InflateForDebugOnly,
    KeepRaw,
}

impl PreviewCleanupAction {
    fn as_str(self) -> &'static str {
        match self {
            Self::Skip => "skip",
            Self::KeepAsPointMarker => "keep_as_point_marker",
            Self::InflateForDebugOnly => "inflate_for_debug_only",
            Self::KeepRaw => "keep_raw",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GeometryMode {
    Proxy,
    Real,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct HybridGeometryDecision {
    mode: GeometryMode,
    reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RealGeometryStats {
    normal_fixed_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum VisualCategory {
    Wall,
    Slab,
    Beam,
    Column,
    Pipe,
    Annotation,
    Terrain,
    Linework,
    Marker,
    Unknown,
}

impl VisualCategory {
    fn as_str(self) -> &'static str {
        match self {
            Self::Wall => "wall",
            Self::Slab => "slab",
            Self::Beam => "beam",
            Self::Column => "column",
            Self::Pipe => "pipe",
            Self::Annotation => "annotation",
            Self::Terrain => "terrain",
            Self::Linework => "linework",
            Self::Marker => "marker",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct SemanticInference {
    strict_category: VisualCategory,
    strict_confidence: f64,
    suggested_category: VisualCategory,
    suggested_confidence: f64,
    matched_rule_id: String,
    inference_reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SemanticRulesConfig {
    pub version: u32,
    pub rules: Vec<SemanticRule>,
    #[serde(skip)]
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SemanticRule {
    pub id: String,
    pub category: String,
    #[serde(default)]
    pub level: String,
    #[serde(default)]
    pub strict_keywords: Vec<String>,
    #[serde(default)]
    pub suggested_keywords: Vec<String>,
    #[serde(default)]
    pub layer_regex: Vec<String>,
    #[serde(default)]
    pub source_regex: Vec<String>,
    #[serde(default)]
    pub geometry_types: Vec<String>,
    pub confidence: Option<f64>,
    #[serde(default)]
    pub aspect_hint: Option<String>,
}

impl SemanticRulesConfig {
    pub fn from_json_str(text: &str, source: &str) -> Result<Self> {
        let mut config: Self = serde_json::from_str(text)
            .with_context(|| format!("解析 semantic rules config 失敗：{source}"))?;
        config.source = source.to_string();
        Ok(config)
    }

    fn load_project_default() -> Result<Self> {
        let default_path = find_semantic_rules_path("semantic_rules.default.json");
        let local_path = find_semantic_rules_path("semantic_rules.local.json");
        let mut config = if let Some(default_path) = default_path {
            let text = fs::read_to_string(&default_path)
                .with_context(|| format!("讀取 semantic rules 失敗：{}", default_path.display()))?;
            Self::from_json_str(&text, &default_path.display().to_string())?
        } else {
            Self::from_json_str(
                include_str!("../config/semantic_rules.default.json"),
                "embedded:config/semantic_rules.default.json",
            )?
        };

        if let Some(local_path) = local_path {
            let text = fs::read_to_string(&local_path).with_context(|| {
                format!("讀取 semantic local rules 失敗：{}", local_path.display())
            })?;
            let local = Self::from_json_str(&text, &local_path.display().to_string())?;
            config.merge_override(local);
        }
        Ok(config)
    }

    fn merge_override(&mut self, local: Self) {
        self.version = self.version.max(local.version);
        self.source = format!("{}+{}", self.source, local.source);
        for rule in local.rules {
            if let Some(index) = self
                .rules
                .iter()
                .position(|existing| existing.id == rule.id)
            {
                self.rules[index] = rule;
            } else {
                self.rules.push(rule);
            }
        }
    }
}

fn find_semantic_rules_path(file_name: &str) -> Option<std::path::PathBuf> {
    let cwd = std::env::current_dir().ok()?;
    for dir in cwd.ancestors() {
        let candidate = dir.join("config").join(file_name);
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

pub fn build_minimal_geometry_preview(
    source_id: &str,
    origin_epsg3826: [f64; 3],
    origin_wgs84: [f64; 3],
    model_matrix: [f64; 16],
    features: &[GeometryPreviewFeature],
) -> Result<GeometryPreviewBuildOutput> {
    let semantic_rules = SemanticRulesConfig::load_project_default()?;
    build_minimal_geometry_preview_with_semantic_rules(
        source_id,
        origin_epsg3826,
        origin_wgs84,
        model_matrix,
        features,
        &semantic_rules,
    )
}

pub fn build_minimal_geometry_preview_with_semantic_rules(
    source_id: &str,
    origin_epsg3826: [f64; 3],
    origin_wgs84: [f64; 3],
    model_matrix: [f64; 16],
    features: &[GeometryPreviewFeature],
    semantic_rules: &SemanticRulesConfig,
) -> Result<GeometryPreviewBuildOutput> {
    build_hybrid_geometry_preview_with_semantic_rules(
        source_id,
        origin_epsg3826,
        origin_wgs84,
        model_matrix,
        features,
        semantic_rules,
        &GeometryPreviewBuildOptions::default(),
    )
}

pub fn build_hybrid_geometry_preview_with_semantic_rules(
    source_id: &str,
    origin_epsg3826: [f64; 3],
    origin_wgs84: [f64; 3],
    model_matrix: [f64; 16],
    features: &[GeometryPreviewFeature],
    semantic_rules: &SemanticRulesConfig,
    options: &GeometryPreviewBuildOptions,
) -> Result<GeometryPreviewBuildOutput> {
    ensure!(!features.is_empty(), "geometry preview has no features");
    ensure!(
        features.len() <= u16::MAX as usize,
        "geometry preview has {} features; split preview is required before u16 batch ids",
        features.len()
    );

    let mut mesh = Mesh::new();
    let mut source_ids = BTreeSet::new();
    let mut line_feature_count = 0;
    let mut surface_feature_count = 0;
    let mut fallback_feature_count = 0;
    let mut skipped_tiny_feature_count = 0;
    let mut debug_marker_count = 0;
    let mut degenerate_skipped_count = 0;
    let mut debug_inflated_feature_count = 0;
    let mut proxy_feature_count = 0;
    let mut real_geometry_feature_count = 0;
    let mut proxy_reason_counts = BTreeMap::new();
    let mut real_geometry_reason_counts = BTreeMap::new();
    let mut normal_fixed_count = 0;
    let mut double_sided_surface_count = 0;
    let mut material_category_counts = BTreeMap::new();
    let mut linework_category_count = 0;
    let mut strict_category_counts = BTreeMap::new();
    let mut suggested_category_counts = BTreeMap::new();
    let mut category_confidence_histogram = BTreeMap::new();
    let mut semantic_matched_rule_counts = BTreeMap::new();

    for (batch_id, feature) in features.iter().enumerate() {
        if source_id != "*" && feature.source_id != source_id {
            bail!(
                "geometry preview feature source mismatch: expected {source_id}, got {}",
                feature.source_id
            );
        }
        source_ids.insert(feature.source_id.clone());
        let kind = preview_kind(feature);
        let cleanup_action = preview_cleanup_action(feature);
        let semantic = semantic_inference(feature, kind, cleanup_action, semantic_rules);
        *strict_category_counts
            .entry(semantic.strict_category.as_str().to_string())
            .or_insert(0) += 1;
        *suggested_category_counts
            .entry(semantic.suggested_category.as_str().to_string())
            .or_insert(0) += 1;
        add_confidence_bucket(
            &mut category_confidence_histogram,
            "strict",
            semantic.strict_category,
            semantic.strict_confidence,
        );
        add_confidence_bucket(
            &mut category_confidence_histogram,
            "suggested",
            semantic.suggested_category,
            semantic.suggested_confidence,
        );
        *semantic_matched_rule_counts
            .entry(semantic.matched_rule_id.clone())
            .or_insert(0) += 1;
        *material_category_counts
            .entry(material_category_name(
                &semantic,
                options.material_mode,
                feature,
            ))
            .or_insert(0) += 1;
        if semantic.suggested_category == VisualCategory::Linework {
            linework_category_count += 1;
        }
        match kind {
            PreviewKind::Line => {
                line_feature_count += 1;
            }
            PreviewKind::Surface => {
                surface_feature_count += 1;
                double_sided_surface_count += 1;
            }
            PreviewKind::Fallback => {
                fallback_feature_count += 1;
            }
        }

        let Some(bbox) = effective_preview_bbox_with_options(feature, cleanup_action, options)?
        else {
            skipped_tiny_feature_count += 1;
            degenerate_skipped_count += 1;
            continue;
        };
        let color = match cleanup_action {
            PreviewCleanupAction::Skip => unreachable!("skip already returned None"),
            PreviewCleanupAction::KeepAsPointMarker => {
                debug_marker_count += 1;
                preview_material_color(feature, &semantic, options.material_mode)
            }
            PreviewCleanupAction::InflateForDebugOnly => {
                debug_inflated_feature_count += 1;
                preview_material_color(feature, &semantic, options.material_mode)
            }
            PreviewCleanupAction::KeepRaw => {
                preview_material_color(feature, &semantic, options.material_mode)
            }
        };
        let wkt = options
            .geometry_wkt_cache
            .get(&(feature.source_id.clone(), feature.feature_id));
        let decision = hybrid_geometry_decision(feature, kind, cleanup_action, &semantic, wkt);
        match decision.mode {
            GeometryMode::Real => {
                let real = wkt
                    .and_then(|text| {
                        append_real_geometry(
                            &mut mesh,
                            text,
                            feature,
                            origin_epsg3826,
                            batch_id as u16,
                            color,
                            options,
                        )
                        .ok()
                    })
                    .flatten();
                if let Some(stats) = real {
                    real_geometry_feature_count += 1;
                    normal_fixed_count += stats.normal_fixed_count;
                    *real_geometry_reason_counts
                        .entry(decision.reason)
                        .or_insert(0) += 1;
                } else {
                    proxy_feature_count += 1;
                    *proxy_reason_counts
                        .entry("real_geometry_invalid_fallback".to_string())
                        .or_insert(0) += 1;
                    append_proxy_geometry(
                        &mut mesh,
                        bbox,
                        feature,
                        origin_epsg3826,
                        batch_id as u16,
                        color,
                    );
                }
            }
            GeometryMode::Proxy => {
                proxy_feature_count += 1;
                *proxy_reason_counts.entry(decision.reason).or_insert(0) += 1;
                append_proxy_geometry(
                    &mut mesh,
                    bbox,
                    feature,
                    origin_epsg3826,
                    batch_id as u16,
                    color,
                );
            }
        }
    }

    ensure!(!mesh.is_empty(), "geometry preview mesh is empty");
    let local_bbox = bounds_to_bbox(mesh.bounds);
    let approved_source_ids: Vec<_> = source_ids.into_iter().collect();
    let feature_count = features.len();
    let strict_unknown_ratio = unknown_ratio(&strict_category_counts, feature_count);
    let suggested_unknown_ratio = unknown_ratio(&suggested_category_counts, feature_count);
    let visual_category_counts = suggested_category_counts.clone();
    let extras = json!({
        "preview": "minimal_geometry_preview",
        "feature_count": feature_count,
        "source_ids": approved_source_ids.clone(),
        "visual_category_counts": visual_category_counts.clone(),
        "strict_category_counts": strict_category_counts.clone(),
        "suggested_category_counts": suggested_category_counts.clone(),
        "semanticRulesSource": semantic_rules.source.clone(),
        "semanticRulesVersion": semantic_rules.version,
        "geometry_mode": "hybrid_proxy_real_pilot",
        "note": "Hybrid preview; high-confidence WKT may use real geometry, other features use conservative proxy"
    });
    let glb = build_glb_without_batch_ids(&mesh, Some(extras))?;
    let semantic_classification_note = "suggested_unknown_ratio is default rules suggested classification, not formal BIM classification".to_string();
    let report = GeometryPublishReport {
        generated_at: chrono_like_now(),
        preview_version: 2,
        source_count: approved_source_ids.len(),
        approved_source_ids,
        feature_count,
        line_feature_count,
        surface_feature_count,
        fallback_feature_count,
        skipped_tiny_feature_count,
        debug_marker_count,
        degenerate_skipped_count,
        debug_inflated_feature_count,
        proxy_feature_count,
        real_geometry_feature_count,
        proxy_reason_counts,
        real_geometry_reason_counts,
        skipped_degenerate_count: degenerate_skipped_count,
        normal_fixed_count,
        double_sided_surface_count,
        material_category_counts,
        linework_category_count,
        visual_category_counts,
        strict_category_counts,
        suggested_category_counts,
        strict_semantic_coverage: 1.0 - strict_unknown_ratio,
        suggested_semantic_coverage: 1.0 - suggested_unknown_ratio,
        strict_unknown_ratio,
        suggested_unknown_ratio,
        category_confidence_histogram,
        semantic_rules_source: semantic_rules.source.clone(),
        semantic_rules_version: semantic_rules.version,
        semantic_matched_rule_counts,
        line_width_exaggeration: options.line_width_mode.multiplier(),
        surface_shading_mode: format!(
            "hybrid_{}_{}_with_normals",
            options.material_mode.as_str(),
            options.line_width_mode.as_str()
        ),
        double_side_debug_available: true,
        vertex_count: mesh.positions.len(),
        triangle_count: mesh.triangle_count(),
        origin_epsg3826,
        origin_wgs84,
        model_matrix,
        local_bbox,
        raw_glb_path: "raw.glb".to_string(),
        tile_glb_path: "tile.glb".to_string(),
        tileset_path: "tileset.json".to_string(),
        preview_variants: default_preview_variants(),
        geometry_file_size: glb.len() as u64,
        semantic_classification_note,
        warnings: vec![
            "hybrid preview uses real WKT geometry only for high-confidence pilot features; fallback stays bbox proxy"
                .to_string(),
        ],
    };

    Ok(GeometryPreviewBuildOutput { glb, mesh, report })
}

pub fn build_geometry_preview_tileset_json(model_matrix: [f64; 16], local_bbox: [f64; 6]) -> Value {
    build_geometry_preview_tileset_json_with_uri(model_matrix, local_bbox, "tile.glb")
}

pub fn build_geometry_preview_tileset_json_with_uri(
    model_matrix: [f64; 16],
    local_bbox: [f64; 6],
    content_uri: &str,
) -> Value {
    let cx = (local_bbox[0] + local_bbox[3]) * 0.5;
    let cy = (local_bbox[1] + local_bbox[4]) * 0.5;
    let cz = (local_bbox[2] + local_bbox[5]) * 0.5;
    let hx = ((local_bbox[3] - local_bbox[0]).abs() * 0.5).max(0.5);
    let hy = ((local_bbox[4] - local_bbox[1]).abs() * 0.5).max(0.5);
    let hz = ((local_bbox[5] - local_bbox[2]).abs() * 0.5).max(0.5);
    json!({
        "asset": {
            "version": "1.1",
            "generator": "ifc_to_3dtiles Phase 1K minimal geometry preview"
        },
        "geometricError": 0,
        "root": {
            "boundingVolume": {
                "box": [cx, cy, cz, hx, 0, 0, 0, hy, 0, 0, 0, hz]
            },
            "geometricError": 0,
            "refine": "ADD",
            "transform": model_matrix,
            "content": {
                "uri": content_uri
            }
        }
    })
}

pub fn build_geometry_diagnostic_report(
    source_epsg: u32,
    origin_epsg3826: [f64; 3],
    origin_wgs84: [f64; 3],
    model_matrix: [f64; 16],
    source_bbox: [f64; 6],
    features: &[GeometryPreviewFeature],
) -> Result<GeometryDiagnosticReport> {
    let semantic_rules = SemanticRulesConfig::load_project_default()?;
    build_geometry_diagnostic_report_with_semantic_rules(
        source_epsg,
        origin_epsg3826,
        origin_wgs84,
        model_matrix,
        source_bbox,
        features,
        &semantic_rules,
    )
}

pub fn build_geometry_diagnostic_report_with_semantic_rules(
    source_epsg: u32,
    origin_epsg3826: [f64; 3],
    origin_wgs84: [f64; 3],
    model_matrix: [f64; 16],
    source_bbox: [f64; 6],
    features: &[GeometryPreviewFeature],
    semantic_rules: &SemanticRulesConfig,
) -> Result<GeometryDiagnosticReport> {
    ensure!(
        !features.is_empty(),
        "geometry diagnostic report has no features"
    );

    let model_matrix_finite = model_matrix.iter().all(|value| value.is_finite());
    let mut category_counts = BTreeMap::new();
    let mut diagnostic_features = Vec::with_capacity(features.len());
    let mut bad_feature_count = 0;
    let mut bbox_mismatch_count = 0;
    let mut outlier_geometry_count = 0;
    let mut source_ids = BTreeSet::new();
    let source_bbox = normalize_bbox(source_bbox);

    for feature in features {
        source_ids.insert(feature.source_id.clone());
        let diagnostic = diagnose_geometry_feature(
            source_epsg,
            origin_epsg3826,
            model_matrix_finite,
            source_bbox,
            feature,
            semantic_rules,
        )?;
        if diagnostic.problem_category != "none" {
            bad_feature_count += 1;
        }
        if diagnostic.bbox_tolerance_exceeded {
            bbox_mismatch_count += 1;
        }
        if diagnostic.outlier_geometry {
            outlier_geometry_count += 1;
        }
        *category_counts
            .entry(diagnostic.problem_category.clone())
            .or_insert(0) += 1;
        diagnostic_features.push(diagnostic);
    }
    assign_size_percentiles(&mut diagnostic_features);
    for feature in &mut diagnostic_features {
        feature.severity_score = severity_score(feature);
    }

    Ok(GeometryDiagnosticReport {
        generated_at: chrono_like_now(),
        diagnostic_version: 1,
        source_count: source_ids.len(),
        feature_count: diagnostic_features.len(),
        bad_feature_count,
        bbox_mismatch_count,
        outlier_geometry_count,
        category_counts,
        semantic_rules_source: semantic_rules.source.clone(),
        semantic_rules_version: semantic_rules.version,
        tolerances: GeometryDiagnosticTolerances {
            center_distance_m: DIAGNOSTIC_CENTER_TOLERANCE_M,
            size_ratio: DIAGNOSTIC_SIZE_RATIO_TOLERANCE,
            source_margin_m: DIAGNOSTIC_SOURCE_MARGIN_M,
        },
        source_bbox,
        source_bbox_wgs84: bbox_to_wgs84(source_epsg, source_bbox),
        origin_epsg3826,
        origin_wgs84,
        model_matrix_finite,
        features: diagnostic_features,
        warnings: vec![
            "diagnostic report classifies proxy preview geometry; it does not repair CAD/BIM geometry"
                .to_string(),
        ],
    })
}

pub fn build_geometry_transform_diff_report(
    diagnostic: &GeometryDiagnosticReport,
) -> Result<GeometryTransformDiffReport> {
    let normal_centers: Vec<[f64; 3]> = diagnostic
        .features
        .iter()
        .filter(|feature| {
            feature.problem_category == "none"
                && !feature.bbox_tolerance_exceeded
                && !feature.outlier_geometry
        })
        .map(|feature| feature.center)
        .collect();
    let source_center = bbox_center(diagnostic.source_bbox);
    let mut features = Vec::new();
    let mut possible_cause_histogram = BTreeMap::new();
    let mut far_away_feature_ids = Vec::new();
    let mut mismatch_feature_count = 0;

    for feature in &diagnostic.features {
        let include = feature.bbox_tolerance_exceeded
            || feature.outlier_geometry
            || feature.problem_flags.iter().any(|flag| {
                flag == "bbox_mismatch" || flag == "transform_mismatch" || flag == "far_away"
            });
        if !include {
            continue;
        }
        if feature.bbox_tolerance_exceeded {
            mismatch_feature_count += 1;
        }
        if feature.outlier_geometry || feature.problem_flags.iter().any(|flag| flag == "far_away") {
            far_away_feature_ids.push(feature.feature_id);
        }
        let diff = transform_diff_feature(feature, source_center, &normal_centers);
        *possible_cause_histogram
            .entry(diff.possible_cause.clone())
            .or_insert(0) += 1;
        features.push(diff);
    }

    Ok(GeometryTransformDiffReport {
        report_type: "geometryTransformDiffReport".to_string(),
        generated_at: chrono_like_now(),
        report_version: 1,
        transform_diff_feature_count: features.len(),
        mismatch_feature_count,
        far_away_feature_count: far_away_feature_ids.len(),
        possible_cause_histogram,
        far_away_feature_ids,
        features,
        warnings: vec![
            "diagnostics only; Phase 1M does not modify geometry or viewer behavior".to_string(),
        ],
    })
}

pub fn write_geometry_preview_outputs(input: &Path, output: &Path) -> Result<()> {
    let preview_dir = output.join("geometry_preview");
    fs::create_dir_all(&preview_dir)
        .with_context(|| format!("建立 geometry preview 目錄失敗：{}", preview_dir.display()))?;

    let manifest: ProjectManifest = read_json(&input.join("source_manifest.json"))?;
    let approvals = read_approval_manifests(&input.join("qa"))?;
    let conn = Connection::open(input.join("project_inspect.db"))
        .with_context(|| "開啟 project_inspect.db 失敗".to_string())?;
    let source_map: HashMap<_, _> = manifest
        .sources
        .iter()
        .map(|source| (source.id.clone(), source))
        .collect();

    let mut approved_source_ids = Vec::new();
    let mut features = Vec::new();
    let mut source_bboxes = Vec::new();
    for approval in &approvals.approved.sources {
        let source = source_map.get(&approval.source_id).with_context(|| {
            format!(
                "approved source 不在 source_manifest：{}",
                approval.source_id
            )
        })?;
        approved_source_ids.push(approval.source_id.clone());
        if let Some(bbox) = read_source_percentile_bbox(&conn, &approval.source_id)?
            .or(source.percentile_bbox)
            .or(source.raw_bbox)
        {
            source_bboxes.push(bbox);
        }
        features.extend(read_geometry_preview_features(&conn, &approval.source_id)?);
    }
    ensure!(
        !approved_source_ids.is_empty(),
        "沒有 approved source 可產生 preview"
    );
    ensure!(
        !features.is_empty(),
        "approved source 沒有 entity bbox 可產生 preview"
    );

    let merged_bbox = merge_bboxes(&source_bboxes).unwrap_or_else(|| {
        merge_bboxes(
            &features
                .iter()
                .map(|feature| feature.bbox)
                .collect::<Vec<_>>(),
        )
        .unwrap_or([0.0; 6])
    });
    let origin_epsg3826 = bbox_center(merged_bbox);
    let lonlat = project_to_wgs84(manifest.source_epsg, origin_epsg3826[0], origin_epsg3826[1])?;
    let origin_wgs84 = [lonlat.lon_deg, lonlat.lat_deg, origin_epsg3826[2]];
    let model_matrix = enu_to_ecef_transform(lonlat.lon_deg, lonlat.lat_deg, origin_epsg3826[2]);
    let semantic_rules = SemanticRulesConfig::load_project_default()?;
    let wkt_cache = read_geometry_wkt_cache(&conn, &approved_source_ids)?;
    let default_options = GeometryPreviewBuildOptions {
        geometry_wkt_cache: wkt_cache.clone(),
        line_width_mode: PreviewLineWidthMode::Wide,
        material_mode: PreviewMaterialMode::Category,
    };
    let preview = build_hybrid_geometry_preview_with_semantic_rules(
        "*",
        origin_epsg3826,
        origin_wgs84,
        model_matrix,
        &features,
        &semantic_rules,
        &default_options,
    )?;
    let diagnostic = build_geometry_diagnostic_report_with_semantic_rules(
        manifest.source_epsg,
        origin_epsg3826,
        origin_wgs84,
        model_matrix,
        merged_bbox,
        &features,
        &semantic_rules,
    )?;
    let transform_diff = build_geometry_transform_diff_report(&diagnostic)?;

    fs::write(preview_dir.join("raw.glb"), &preview.glb)
        .with_context(|| "寫入 raw.glb 失敗".to_string())?;
    fs::write(preview_dir.join("tile.glb"), &preview.glb)
        .with_context(|| "寫入 tile.glb 失敗".to_string())?;
    fs::write(
        preview_dir.join("tileset.json"),
        serde_json::to_vec_pretty(&build_geometry_preview_tileset_json(
            preview.report.model_matrix,
            preview.report.local_bbox,
        ))?,
    )
    .with_context(|| "寫入 geometry preview tileset.json 失敗".to_string())?;
    fs::write(
        preview_dir.join("geometry_publish_report.json"),
        serde_json::to_vec_pretty(&preview.report)?,
    )
    .with_context(|| "寫入 geometry_publish_report.json 失敗".to_string())?;
    fs::write(
        preview_dir.join("geometry_fidelity_report.json"),
        serde_json::to_vec_pretty(&geometry_fidelity_report_from_publish(&preview.report))?,
    )
    .with_context(|| "寫入 geometry_fidelity_report.json 失敗".to_string())?;
    fs::write(
        output.join("geometry_fidelity_report.json"),
        serde_json::to_vec_pretty(&geometry_fidelity_report_from_publish(&preview.report))?,
    )
    .with_context(|| "寫入 publish root geometry_fidelity_report.json 失敗".to_string())?;
    write_geometry_preview_variants(
        &preview_dir,
        origin_epsg3826,
        origin_wgs84,
        model_matrix,
        &features,
        &semantic_rules,
        &wkt_cache,
    )?;
    fs::write(
        preview_dir.join("geometry_diagnostic_report.json"),
        serde_json::to_vec_pretty(&diagnostic)?,
    )
    .with_context(|| "寫入 geometry_diagnostic_report.json 失敗".to_string())?;
    fs::write(
        output.join("geometry_diagnostic_report.json"),
        serde_json::to_vec_pretty(&diagnostic)?,
    )
    .with_context(|| "寫入 publish root geometry_diagnostic_report.json 失敗".to_string())?;
    fs::write(
        output.join("geometry_transform_diff_report.json"),
        serde_json::to_vec_pretty(&transform_diff)?,
    )
    .with_context(|| "寫入 geometry_transform_diff_report.json 失敗".to_string())?;

    Ok(())
}

fn preview_kind(feature: &GeometryPreviewFeature) -> PreviewKind {
    let kind = feature.geometry_type.to_ascii_uppercase();
    if kind.contains("LINE") || kind.contains("CURVE") {
        PreviewKind::Line
    } else if kind.contains("POLYGON")
        || kind.contains("POLYHEDRALSURFACE")
        || kind.contains("TRIANGLE")
        || kind.contains("TIN")
        || kind.contains("GEOMETRYCOLLECTION")
    {
        PreviewKind::Surface
    } else {
        PreviewKind::Fallback
    }
}

fn expand_bbox(bbox: [f64; 6], min_thickness: f64) -> Result<[f64; 6]> {
    ensure!(
        bbox.iter().all(|value| value.is_finite()),
        "preview bbox contains non-finite coordinate"
    );
    let mut out = bbox;
    for axis in 0..3 {
        if out[axis + 3] < out[axis] {
            out.swap(axis, axis + 3);
        }
        let size = out[axis + 3] - out[axis];
        if size < min_thickness {
            let center = (out[axis] + out[axis + 3]) * 0.5;
            out[axis] = center - min_thickness * 0.5;
            out[axis + 3] = center + min_thickness * 0.5;
        }
    }
    Ok(out)
}

fn preview_cleanup_action(feature: &GeometryPreviewFeature) -> PreviewCleanupAction {
    if !feature.bbox.iter().all(|value| value.is_finite()) {
        return PreviewCleanupAction::Skip;
    }
    let bbox = normalize_bbox(feature.bbox);
    let size = bbox_size(bbox);
    let diagonal = bbox_diagonal(bbox);
    let mut sorted_size = size;
    sorted_size.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let has_debug_value = has_meaningful_debug_metadata(feature);

    match preview_kind(feature) {
        PreviewKind::Line => {
            if diagonal < TINY_LINE_LENGTH_M {
                if has_debug_value {
                    PreviewCleanupAction::KeepAsPointMarker
                } else {
                    PreviewCleanupAction::Skip
                }
            } else if size.iter().any(|axis| *axis < LINE_THICKNESS_M) {
                PreviewCleanupAction::InflateForDebugOnly
            } else {
                PreviewCleanupAction::KeepRaw
            }
        }
        PreviewKind::Surface | PreviewKind::Fallback => {
            let surface_area_hint = sorted_size[1] * sorted_size[2];
            if surface_area_hint < TINY_SURFACE_AREA_M2 {
                if has_debug_value {
                    PreviewCleanupAction::KeepAsPointMarker
                } else {
                    PreviewCleanupAction::Skip
                }
            } else if size.iter().any(|axis| *axis < SURFACE_MIN_THICKNESS_M) {
                PreviewCleanupAction::InflateForDebugOnly
            } else {
                PreviewCleanupAction::KeepRaw
            }
        }
    }
}

fn has_meaningful_debug_metadata(feature: &GeometryPreviewFeature) -> bool {
    let layer = feature.layer.trim();
    !layer.is_empty() && layer != "0"
}

fn effective_preview_bbox(
    feature: &GeometryPreviewFeature,
    action: PreviewCleanupAction,
) -> Result<Option<[f64; 6]>> {
    effective_preview_bbox_with_options(feature, action, &GeometryPreviewBuildOptions::default())
}

fn effective_preview_bbox_with_options(
    feature: &GeometryPreviewFeature,
    action: PreviewCleanupAction,
    options: &GeometryPreviewBuildOptions,
) -> Result<Option<[f64; 6]>> {
    let kind = preview_kind(feature);
    let min_thickness = match kind {
        PreviewKind::Line => LINE_THICKNESS_M * options.line_width_mode.multiplier(),
        PreviewKind::Surface | PreviewKind::Fallback => SURFACE_MIN_THICKNESS_M,
    };
    let bbox = normalize_bbox(feature.bbox);
    match action {
        PreviewCleanupAction::Skip => Ok(None),
        PreviewCleanupAction::KeepAsPointMarker => {
            Ok(Some(marker_bbox(bbox_center(bbox), DEBUG_MARKER_SIZE_M)))
        }
        PreviewCleanupAction::InflateForDebugOnly => Ok(Some(expand_bbox(bbox, min_thickness)?)),
        PreviewCleanupAction::KeepRaw => Ok(Some(expand_bbox(bbox, min_thickness)?)),
    }
}

fn hybrid_geometry_decision(
    feature: &GeometryPreviewFeature,
    kind: PreviewKind,
    cleanup_action: PreviewCleanupAction,
    semantic: &SemanticInference,
    wkt: Option<&String>,
) -> HybridGeometryDecision {
    if cleanup_action == PreviewCleanupAction::Skip {
        return proxy_decision("degenerate_skipped");
    }
    if cleanup_action == PreviewCleanupAction::KeepAsPointMarker {
        return proxy_decision("debug_marker");
    }
    if wkt.is_none() {
        return proxy_decision("missing_wkt");
    }
    if semantic.suggested_category == VisualCategory::Unknown
        || semantic.suggested_category == VisualCategory::Annotation
        || semantic.suggested_category == VisualCategory::Marker
    {
        return proxy_decision("annotation_unknown_or_marker");
    }
    if !has_high_geometry_confidence(semantic) {
        return proxy_decision("low_confidence");
    }
    match kind {
        PreviewKind::Line => HybridGeometryDecision {
            mode: GeometryMode::Real,
            reason: "high_confidence_linework_wkt".to_string(),
        },
        PreviewKind::Surface if real_surface_type_supported(&feature.geometry_type) => {
            HybridGeometryDecision {
                mode: GeometryMode::Real,
                reason: "high_confidence_surface_wkt".to_string(),
            }
        }
        PreviewKind::Surface => proxy_decision("unsupported_surface_wkt"),
        PreviewKind::Fallback => proxy_decision("unsupported_geometry_type"),
    }
}

fn proxy_decision(reason: &str) -> HybridGeometryDecision {
    HybridGeometryDecision {
        mode: GeometryMode::Proxy,
        reason: reason.to_string(),
    }
}

fn has_high_geometry_confidence(semantic: &SemanticInference) -> bool {
    semantic.strict_confidence >= 0.85 || semantic.suggested_confidence >= 0.75
}

fn real_surface_type_supported(geometry_type: &str) -> bool {
    let upper = geometry_type.to_ascii_uppercase();
    upper.contains("POLYGON") || upper.contains("TRIANGLE")
}

fn append_proxy_geometry(
    mesh: &mut Mesh,
    bbox: [f64; 6],
    feature: &GeometryPreviewFeature,
    origin: [f64; 3],
    batch_id: u16,
    color: [f32; 4],
) {
    if preview_cleanup_action(feature) == PreviewCleanupAction::KeepAsPointMarker {
        append_debug_marker(mesh, bbox, origin, batch_id, color);
    } else {
        append_preview_box(mesh, bbox, origin, batch_id, color);
    }
}

fn append_real_geometry(
    mesh: &mut Mesh,
    wkt: &str,
    feature: &GeometryPreviewFeature,
    origin: [f64; 3],
    batch_id: u16,
    color: [f32; 4],
    options: &GeometryPreviewBuildOptions,
) -> Result<Option<RealGeometryStats>> {
    let scan = scan_wkt_coordinates(wkt).map_err(anyhow::Error::msg)?;
    if scan
        .points
        .iter()
        .any(|point| !point.iter().all(|value| value.is_finite()))
    {
        return Ok(None);
    }
    match preview_kind(feature) {
        PreviewKind::Line => {
            append_real_line_geometry(mesh, &scan.points, origin, batch_id, color, options)
        }
        PreviewKind::Surface => {
            append_real_surface_geometry(mesh, &scan.points, origin, batch_id, color)
        }
        PreviewKind::Fallback => Ok(None),
    }
}

fn append_real_line_geometry(
    mesh: &mut Mesh,
    points: &[[f64; 3]],
    origin: [f64; 3],
    batch_id: u16,
    color: [f32; 4],
    options: &GeometryPreviewBuildOptions,
) -> Result<Option<RealGeometryStats>> {
    if points.len() < 2 {
        return Ok(None);
    }
    let thickness = LINE_THICKNESS_M * options.line_width_mode.multiplier();
    let mut segment_count = 0;
    for segment in points.windows(2) {
        let a = Vec3::new(segment[0][0], segment[0][1], segment[0][2]);
        let b = Vec3::new(segment[1][0], segment[1][1], segment[1][2]);
        let length = (b - a).length();
        if length < TINY_LINE_LENGTH_M {
            continue;
        }
        let splits = (length / 50.0).ceil().max(1.0) as usize;
        for index in 0..splits {
            let t0 = index as f64 / splits as f64;
            let t1 = (index + 1) as f64 / splits as f64;
            let p0 = a + (b - a) * t0;
            let p1 = a + (b - a) * t1;
            let bbox = expand_bbox(
                bbox_from_two_points(p0.to_array(), p1.to_array()),
                thickness,
            )?;
            append_preview_box(mesh, bbox, origin, batch_id, color);
            segment_count += 1;
        }
    }
    if segment_count == 0 {
        return Ok(None);
    }
    Ok(Some(RealGeometryStats {
        normal_fixed_count: 0,
    }))
}

fn append_real_surface_geometry(
    mesh: &mut Mesh,
    points: &[[f64; 3]],
    origin: [f64; 3],
    batch_id: u16,
    color: [f32; 4],
) -> Result<Option<RealGeometryStats>> {
    let mut ring = points.to_vec();
    while ring.len() >= 2 && distance3(*ring.first().unwrap(), *ring.last().unwrap()) <= 1e-9 {
        ring.pop();
    }
    if ring.len() < 3 {
        return Ok(None);
    }
    let anchor = local_point(ring[0], origin);
    let mut triangle_count = 0;
    let mut normal_fixed_count = 0;
    for index in 1..ring.len().saturating_sub(1) {
        let b = local_point(ring[index], origin);
        let c = local_point(ring[index + 1], origin);
        if append_triangle_auto_normal(mesh, anchor, b, c, batch_id, color) {
            triangle_count += 1;
            normal_fixed_count += 1;
        }
    }
    if triangle_count == 0 {
        return Ok(None);
    }
    Ok(Some(RealGeometryStats { normal_fixed_count }))
}

fn append_debug_marker(
    mesh: &mut Mesh,
    bbox: [f64; 6],
    origin: [f64; 3],
    batch_id: u16,
    color: [f32; 4],
) {
    append_preview_box(mesh, bbox, origin, batch_id, color);
    let center = bbox_center(bbox);
    let size = bbox_size(bbox);
    let span = size[0].max(size[1]).max(size[2]).max(DEBUG_MARKER_SIZE_M) * 0.75;
    let arms = [
        (
            [center[0] - span, center[1], center[2]],
            [center[0] + span, center[1], center[2]],
        ),
        (
            [center[0], center[1] - span, center[2]],
            [center[0], center[1] + span, center[2]],
        ),
        (
            [center[0], center[1], center[2] - span],
            [center[0], center[1], center[2] + span],
        ),
    ];
    for (a, b) in arms {
        let Ok(arm_bbox) = expand_bbox(bbox_from_two_points(a, b), LINE_THICKNESS_M) else {
            continue;
        };
        append_preview_box(mesh, arm_bbox, origin, batch_id, color);
    }
}

fn append_triangle_auto_normal(
    mesh: &mut Mesh,
    a: [f64; 3],
    b: [f64; 3],
    c: [f64; 3],
    batch_id: u16,
    color: [f32; 4],
) -> bool {
    let ab = Vec3::new(b[0] - a[0], b[1] - a[1], b[2] - a[2]);
    let ac = Vec3::new(c[0] - a[0], c[1] - a[1], c[2] - a[2]);
    let normal = ab.cross(ac);
    if normal.length() <= 1e-9 {
        return false;
    }
    append_triangle(
        mesh,
        a,
        b,
        c,
        normal.normalized().to_array(),
        batch_id,
        color,
    );
    true
}

fn bbox_from_two_points(a: [f64; 3], b: [f64; 3]) -> [f64; 6] {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].min(b[2]),
        a[0].max(b[0]),
        a[1].max(b[1]),
        a[2].max(b[2]),
    ]
}

fn marker_bbox(center: [f64; 3], size: f64) -> [f64; 6] {
    let half = size * 0.5;
    [
        center[0] - half,
        center[1] - half,
        center[2] - half,
        center[0] + half,
        center[1] + half,
        center[2] + half,
    ]
}

fn semantic_inference(
    feature: &GeometryPreviewFeature,
    kind: PreviewKind,
    cleanup_action: PreviewCleanupAction,
    semantic_rules: &SemanticRulesConfig,
) -> SemanticInference {
    if cleanup_action == PreviewCleanupAction::KeepAsPointMarker {
        return SemanticInference {
            strict_category: VisualCategory::Marker,
            strict_confidence: 1.0,
            suggested_category: VisualCategory::Marker,
            suggested_confidence: 1.0,
            matched_rule_id: "builtin.cleanup.marker".to_string(),
            inference_reason: "strict:cleanup_marker=>marker".to_string(),
        };
    }
    if matches!(kind, PreviewKind::Line) {
        return SemanticInference {
            strict_category: VisualCategory::Linework,
            strict_confidence: 1.0,
            suggested_category: VisualCategory::Linework,
            suggested_confidence: 1.0,
            matched_rule_id: "builtin.geometry.linework".to_string(),
            inference_reason: "strict:geometry_type:LINESTRING/CURVE=>linework".to_string(),
        };
    }

    if let Some(rule_match) = semantic_rule_match(feature, semantic_rules, true) {
        return SemanticInference {
            strict_category: rule_match.category,
            strict_confidence: rule_match.confidence,
            suggested_category: rule_match.category,
            suggested_confidence: rule_match.confidence,
            matched_rule_id: rule_match.rule_id,
            inference_reason: rule_match.reason,
        };
    }

    if let Some(rule_match) = semantic_rule_match(feature, semantic_rules, false) {
        return SemanticInference {
            strict_category: VisualCategory::Unknown,
            strict_confidence: 0.0,
            suggested_category: rule_match.category,
            suggested_confidence: rule_match.confidence,
            matched_rule_id: rule_match.rule_id,
            inference_reason: rule_match.reason,
        };
    }

    SemanticInference {
        strict_category: VisualCategory::Unknown,
        strict_confidence: 0.0,
        suggested_category: VisualCategory::Unknown,
        suggested_confidence: 0.0,
        matched_rule_id: "none".to_string(),
        inference_reason: "unknown:no_rule_match".to_string(),
    }
}

#[derive(Debug, Clone, PartialEq)]
struct SemanticRuleMatch {
    rule_id: String,
    category: VisualCategory,
    confidence: f64,
    reason: String,
}

fn semantic_rule_match(
    feature: &GeometryPreviewFeature,
    semantic_rules: &SemanticRulesConfig,
    strict: bool,
) -> Option<SemanticRuleMatch> {
    semantic_rules
        .rules
        .iter()
        .filter(|rule| geometry_type_condition_matches(rule, &feature.geometry_type))
        .find_map(|rule| semantic_rule_match_one(feature, rule, strict))
}

fn semantic_rule_match_one(
    feature: &GeometryPreviewFeature,
    rule: &SemanticRule,
    strict: bool,
) -> Option<SemanticRuleMatch> {
    let category = visual_category_from_str(&rule.category)?;
    let original_text = format!(
        "{} {} {}",
        feature.source_id, feature.layer, feature.geometry_type
    );
    let text = original_text.to_ascii_lowercase();
    let level_is_strict = rule.level.eq_ignore_ascii_case("strict");
    let keywords = if strict {
        (&rule.strict_keywords, "strict")
    } else {
        (&rule.suggested_keywords, "suggested")
    }
    .0;
    if let Some(keyword) = first_matching_keyword(
        &text,
        &original_text,
        &keywords.iter().map(String::as_str).collect::<Vec<_>>(),
    ) {
        return Some(rule_match_from_hit(
            feature, rule, category, strict, "keyword", keyword,
        ));
    }

    let regex_hit = first_regex_hit(&rule.layer_regex, &feature.layer)
        .map(|pattern| ("layer_regex", pattern))
        .or_else(|| {
            first_regex_hit(&rule.source_regex, &feature.source_id)
                .map(|pattern| ("source_regex", pattern))
        });
    if let Some((kind, pattern)) = regex_hit {
        if strict == level_is_strict {
            return Some(rule_match_from_hit(
                feature, rule, category, strict, kind, pattern,
            ));
        }
    }

    let geometry_only = rule.strict_keywords.is_empty()
        && rule.suggested_keywords.is_empty()
        && rule.layer_regex.is_empty()
        && rule.source_regex.is_empty()
        && !rule.geometry_types.is_empty();
    if geometry_only && strict == level_is_strict {
        return Some(rule_match_from_hit(
            feature,
            rule,
            category,
            strict,
            "geometry_type",
            feature.geometry_type.clone(),
        ));
    }

    None
}

fn rule_match_from_hit(
    feature: &GeometryPreviewFeature,
    rule: &SemanticRule,
    base_category: VisualCategory,
    strict: bool,
    hit_kind: &str,
    hit_value: String,
) -> SemanticRuleMatch {
    let (category, confidence, aspect_reason) = if rule
        .aspect_hint
        .as_deref()
        .unwrap_or("")
        .eq_ignore_ascii_case("bbox")
    {
        aspect_category(
            feature.bbox,
            base_category,
            rule.confidence.unwrap_or(if strict { 0.92 } else { 0.65 }),
        )
    } else {
        (
            base_category,
            rule.confidence.unwrap_or(if strict { 0.92 } else { 0.65 }),
            "rule",
        )
    };
    let level = if strict { "strict" } else { "suggested" };
    let reason = if aspect_reason == "rule" {
        format!(
            "{level}:rule:{}:{hit_kind}:{hit_value}=>{}",
            rule.id,
            category.as_str()
        )
    } else {
        format!(
            "{level}:rule:{}:{hit_kind}:{hit_value};suggested:aspect_ratio:{aspect_reason}=>{}",
            rule.id,
            category.as_str()
        )
    };
    SemanticRuleMatch {
        rule_id: rule.id.clone(),
        category,
        confidence,
        reason,
    }
}

fn visual_category_from_str(category: &str) -> Option<VisualCategory> {
    match category.to_ascii_lowercase().as_str() {
        "wall" => Some(VisualCategory::Wall),
        "slab" => Some(VisualCategory::Slab),
        "beam" => Some(VisualCategory::Beam),
        "column" => Some(VisualCategory::Column),
        "pipe" => Some(VisualCategory::Pipe),
        "annotation" => Some(VisualCategory::Annotation),
        "terrain" => Some(VisualCategory::Terrain),
        "linework" => Some(VisualCategory::Linework),
        "marker" => Some(VisualCategory::Marker),
        "unknown" => Some(VisualCategory::Unknown),
        _ => None,
    }
}

fn geometry_type_condition_matches(rule: &SemanticRule, geometry_type: &str) -> bool {
    rule.geometry_types.is_empty()
        || rule.geometry_types.iter().any(|expected| {
            geometry_type
                .to_ascii_uppercase()
                .contains(&expected.to_ascii_uppercase())
        })
}

fn first_regex_hit(patterns: &[String], text: &str) -> Option<String> {
    patterns.iter().find_map(|pattern| {
        Regex::new(pattern)
            .ok()
            .filter(|regex| regex.is_match(text))
            .map(|_| pattern.clone())
    })
}

fn first_matching_keyword(text: &str, original_text: &str, needles: &[&str]) -> Option<String> {
    needles.iter().find_map(|needle| {
        if text.contains(&needle.to_ascii_lowercase()) {
            find_original_keyword(original_text, needle).or_else(|| Some((*needle).to_string()))
        } else {
            None
        }
    })
}

fn find_original_keyword(original_text: &str, needle: &str) -> Option<String> {
    if !needle.is_ascii() {
        return original_text.contains(needle).then(|| needle.to_string());
    }
    let lower_text = original_text.to_ascii_lowercase();
    let lower_needle = needle.to_ascii_lowercase();
    lower_text.find(&lower_needle).map(|index| {
        original_text
            .chars()
            .skip(index)
            .take(needle.chars().count())
            .collect()
    })
}

fn aspect_category(
    bbox: [f64; 6],
    default_category: VisualCategory,
    base_confidence: f64,
) -> (VisualCategory, f64, &'static str) {
    let size = bbox_size(normalize_bbox(bbox));
    let mut sorted = size;
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let min_axis = sorted[0];
    let mid_axis = sorted[1].max(1e-9);
    let max_axis = sorted[2].max(1e-9);
    if min_axis <= 0.35 || min_axis / max_axis < 0.08 {
        (
            VisualCategory::Slab,
            base_confidence.max(0.55),
            "flat_plate",
        )
    } else if max_axis / mid_axis >= 4.0 {
        (VisualCategory::Beam, base_confidence.max(0.55), "linear")
    } else if size[2] > size[0].max(size[1]) * 1.5 {
        (
            VisualCategory::Column,
            base_confidence.max(0.55),
            "vertical_slender",
        )
    } else {
        (default_category, base_confidence.max(0.55), "default")
    }
}

fn add_confidence_bucket(
    histogram: &mut BTreeMap<String, usize>,
    prefix: &str,
    category: VisualCategory,
    confidence: f64,
) {
    let bucket = if category == VisualCategory::Unknown || confidence <= 0.0 {
        "unknown"
    } else if confidence >= 0.8 {
        "high"
    } else {
        "medium"
    };
    *histogram.entry(format!("{prefix}_{bucket}")).or_insert(0) += 1;
}

fn unknown_ratio(counts: &BTreeMap<String, usize>, feature_count: usize) -> f64 {
    if feature_count == 0 {
        0.0
    } else {
        *counts.get("unknown").unwrap_or(&0) as f64 / feature_count as f64
    }
}

fn visual_category_color(category: VisualCategory) -> [f32; 4] {
    match category {
        VisualCategory::Wall => [0.35, 0.68, 1.0, 1.0],
        VisualCategory::Slab => [0.55, 0.78, 0.42, 1.0],
        VisualCategory::Beam => [1.0, 0.68, 0.22, 1.0],
        VisualCategory::Column => [0.72, 0.50, 1.0, 1.0],
        VisualCategory::Pipe => [0.20, 0.86, 0.82, 1.0],
        VisualCategory::Annotation => [0.78, 0.82, 0.88, 1.0],
        VisualCategory::Terrain => [0.56, 0.49, 0.34, 1.0],
        VisualCategory::Linework => [1.0, 0.78, 0.24, 1.0],
        VisualCategory::Marker => [1.0, 0.2, 0.75, 1.0],
        VisualCategory::Unknown => [0.68, 0.70, 0.72, 1.0],
    }
}

fn preview_material_color(
    feature: &GeometryPreviewFeature,
    semantic: &SemanticInference,
    mode: PreviewMaterialMode,
) -> [f32; 4] {
    match mode {
        PreviewMaterialMode::Category => visual_category_color(semantic.suggested_category),
        PreviewMaterialMode::Source => source_hash_color(&feature.source_id),
        PreviewMaterialMode::Plain => [0.72, 0.74, 0.76, 1.0],
    }
}

fn material_category_name(
    semantic: &SemanticInference,
    mode: PreviewMaterialMode,
    feature: &GeometryPreviewFeature,
) -> String {
    match mode {
        PreviewMaterialMode::Category => semantic.suggested_category.as_str().to_string(),
        PreviewMaterialMode::Source => format!("source:{}", feature.source_id),
        PreviewMaterialMode::Plain => "plain".to_string(),
    }
}

fn source_hash_color(source_id: &str) -> [f32; 4] {
    let mut hash = 0_u32;
    for byte in source_id.bytes() {
        hash = hash.wrapping_mul(16777619) ^ byte as u32;
    }
    let palette = [
        [0.31, 0.72, 1.0, 1.0],
        [1.0, 0.67, 0.25, 1.0],
        [0.62, 0.86, 0.36, 1.0],
        [0.73, 0.53, 1.0, 1.0],
        [0.26, 0.84, 0.78, 1.0],
    ];
    palette[(hash as usize) % palette.len()]
}

fn default_preview_variants() -> Vec<GeometryPreviewVariant> {
    let mut variants = Vec::new();
    for material_mode in [
        PreviewMaterialMode::Category,
        PreviewMaterialMode::Source,
        PreviewMaterialMode::Plain,
    ] {
        for line_width_mode in [PreviewLineWidthMode::Wide, PreviewLineWidthMode::Thin] {
            let suffix = preview_variant_suffix(material_mode, line_width_mode);
            variants.push(GeometryPreviewVariant {
                material_mode: material_mode.as_str().to_string(),
                line_width_mode: line_width_mode.as_str().to_string(),
                raw_glb_path: if suffix.is_empty() {
                    "raw.glb".to_string()
                } else {
                    format!("raw_{suffix}.glb")
                },
                tile_glb_path: if suffix.is_empty() {
                    "tile.glb".to_string()
                } else {
                    format!("tile_{suffix}.glb")
                },
                tileset_path: if suffix.is_empty() {
                    "tileset.json".to_string()
                } else {
                    format!("tileset_{suffix}.json")
                },
            });
        }
    }
    variants
}

fn preview_variant_suffix(
    material_mode: PreviewMaterialMode,
    line_width_mode: PreviewLineWidthMode,
) -> String {
    if material_mode == PreviewMaterialMode::Category
        && line_width_mode == PreviewLineWidthMode::Wide
    {
        String::new()
    } else {
        format!("{}_{}", material_mode.as_str(), line_width_mode.as_str())
    }
}

fn geometry_fidelity_report_from_publish(report: &GeometryPublishReport) -> GeometryFidelityReport {
    GeometryFidelityReport {
        generated_at: report.generated_at.clone(),
        fidelity_version: 1,
        proxy_feature_count: report.proxy_feature_count,
        real_geometry_feature_count: report.real_geometry_feature_count,
        proxy_reason_counts: report.proxy_reason_counts.clone(),
        real_geometry_reason_counts: report.real_geometry_reason_counts.clone(),
        line_feature_count: report.line_feature_count,
        surface_feature_count: report.surface_feature_count,
        skipped_degenerate_count: report.skipped_degenerate_count,
        normal_fixed_count: report.normal_fixed_count,
        double_sided_surface_count: report.double_sided_surface_count,
        material_category_counts: report.material_category_counts.clone(),
        preview_variants: report.preview_variants.clone(),
        semantic_classification_note: report.semantic_classification_note.clone(),
        warnings: report.warnings.clone(),
    }
}

fn diagnose_geometry_feature(
    source_epsg: u32,
    origin_epsg3826: [f64; 3],
    model_matrix_finite: bool,
    source_bbox: [f64; 6],
    feature: &GeometryPreviewFeature,
    semantic_rules: &SemanticRulesConfig,
) -> Result<GeometryDiagnosticFeature> {
    let kind = preview_kind(feature);
    let cleanup_action = preview_cleanup_action(feature);
    let semantic = semantic_inference(feature, kind, cleanup_action, semantic_rules);
    let pick_bbox = normalize_bbox(feature.bbox);
    let mesh_exported = cleanup_action != PreviewCleanupAction::Skip;
    let bbox = effective_preview_bbox(feature, cleanup_action)?.unwrap_or(pick_bbox);
    let center = bbox_center(bbox);
    let pick_center = bbox_center(pick_bbox);
    let size = bbox_size(bbox);
    let pick_size = bbox_size(pick_bbox);
    let has_nan = bbox
        .iter()
        .chain(pick_bbox.iter())
        .any(|value| value.is_nan());
    let has_infinite = bbox
        .iter()
        .chain(pick_bbox.iter())
        .any(|value| value.is_infinite());
    let bbox_center_distance = distance3(center, pick_center);
    let bbox_size_ratio = max_axis_size_ratio(size, pick_size);
    let bbox_overlap_ratio = bbox_overlap_ratio(bbox, pick_bbox);
    let raw_bbox_tolerance_exceeded = bbox_center_distance > DIAGNOSTIC_CENTER_TOLERANCE_M
        || bbox_size_ratio > DIAGNOSTIC_SIZE_RATIO_TOLERANCE;
    let intentional_debug_geometry = cleanup_action != PreviewCleanupAction::KeepRaw;
    let bbox_tolerance_exceeded = raw_bbox_tolerance_exceeded && !intentional_debug_geometry;
    let mismatch_level = if intentional_debug_geometry {
        "none".to_string()
    } else {
        mismatch_level(bbox_center_distance, bbox_size_ratio)
    };
    let has_degenerate_triangles = mesh_exported && size.iter().any(|value| *value <= 1e-9);
    let degenerate_triangle_count =
        if mesh_exported && (has_degenerate_triangles || has_nan || has_infinite) {
            12
        } else {
            0
        };
    let zero_area_triangle_count = degenerate_triangle_count;
    let duplicate_vertex_ratio = 0.0;
    let line_too_thin = matches!(kind, PreviewKind::Line)
        && pick_size
            .iter()
            .filter(|value| **value < LINE_THICKNESS_M)
            .count()
            >= 1;
    let raw_outlier_geometry =
        !bbox_inside_with_margin(source_bbox, pick_bbox, DIAGNOSTIC_SOURCE_MARGIN_M);
    let outlier_geometry = raw_outlier_geometry && !intentional_debug_geometry;
    let source_center = bbox_center(source_bbox);
    let source_diagonal = bbox_diagonal(source_bbox).max(1.0);
    let diagonal_length = bbox_diagonal(bbox);
    let distance_from_scene_center = distance3(center, source_center);
    let volume = bbox_volume(bbox).max(0.001);
    let triangle_density = 12.0 / volume;
    let abnormal_aspect_ratio = aspect_ratio(size);
    let local_center = local_point(center, origin_epsg3826);
    let transform_status = if has_nan || has_infinite || !model_matrix_finite {
        "non_finite".to_string()
    } else if local_center.iter().any(|value| value.abs() > 100_000.0) {
        "large_local_coordinates".to_string()
    } else {
        "ok".to_string()
    };
    let normal_status = if has_degenerate_triangles || has_nan || has_infinite {
        "degenerate".to_string()
    } else {
        "ok".to_string()
    };

    let mut reasons = Vec::new();
    if has_nan {
        reasons.push("coordinate contains NaN value".to_string());
    }
    if has_infinite {
        reasons.push("coordinate contains infinite value".to_string());
    }
    if !model_matrix_finite {
        reasons.push("model matrix contains non-finite value".to_string());
    }
    if has_degenerate_triangles {
        reasons.push("expanded proxy bbox still has degenerate triangles".to_string());
    }
    match cleanup_action {
        PreviewCleanupAction::Skip => {
            reasons.push("tiny or degenerate feature skipped from preview mesh".to_string());
        }
        PreviewCleanupAction::KeepAsPointMarker => {
            reasons.push("tiny feature emitted as debug point marker".to_string());
        }
        PreviewCleanupAction::InflateForDebugOnly => {
            reasons.push("near-zero feature intentionally inflated for debug preview".to_string());
        }
        PreviewCleanupAction::KeepRaw => {}
    }
    if line_too_thin {
        reasons.push("source line/polyline bbox has zero or tiny thickness".to_string());
    }
    if bbox_tolerance_exceeded {
        reasons.push(format!(
            "geometry bbox differs from pick bbox beyond tolerance: center={:.3}m ratio={:.3}",
            bbox_center_distance, bbox_size_ratio
        ));
    }
    if outlier_geometry {
        reasons.push("feature bbox is outside approved source bbox margin".to_string());
    }
    if abnormal_aspect_ratio > 100.0 {
        reasons.push(format!(
            "feature bbox has abnormal aspect ratio {:.3}",
            abnormal_aspect_ratio
        ));
    }
    if triangle_density > DIAGNOSTIC_HIGH_TRIANGLE_DENSITY {
        reasons.push(format!(
            "feature triangle density is high: {:.3} triangles/m3",
            triangle_density
        ));
    }

    let problem_flags = if intentional_debug_geometry {
        cleanup_problem_flags(cleanup_action)
    } else {
        problem_flags(
            has_nan,
            has_infinite,
            degenerate_triangle_count,
            line_too_thin,
            bbox_tolerance_exceeded,
            outlier_geometry,
            transform_status.as_str(),
            diagonal_length,
            source_diagonal,
            distance_from_scene_center,
            triangle_density,
            abnormal_aspect_ratio,
        )
    };

    let problem_category = if intentional_debug_geometry {
        "none"
    } else if has_nan || has_infinite {
        "coordinate"
    } else if has_degenerate_triangles {
        "face"
    } else if transform_status != "ok" || (bbox_tolerance_exceeded && !line_too_thin) {
        "transform"
    } else if line_too_thin {
        "line"
    } else if outlier_geometry {
        "source"
    } else {
        "none"
    }
    .to_string();

    Ok(GeometryDiagnosticFeature {
        feature_id: feature.feature_id,
        source_id: feature.source_id.clone(),
        layer: feature.layer.clone(),
        category: feature.geometry_type.clone(),
        strict_category: semantic.strict_category.as_str().to_string(),
        strict_confidence: semantic.strict_confidence,
        suggested_category: semantic.suggested_category.as_str().to_string(),
        suggested_confidence: semantic.suggested_confidence,
        matched_rule_id: semantic.matched_rule_id,
        inference_reason: semantic.inference_reason,
        cleanup_action: cleanup_action.as_str().to_string(),
        mesh_exported,
        vertex_count: if mesh_exported { 36 } else { 0 },
        triangle_count: if mesh_exported { 12 } else { 0 },
        bbox,
        pick_bbox,
        bbox_wgs84: bbox_to_wgs84(source_epsg, bbox),
        pick_bbox_wgs84: bbox_to_wgs84(source_epsg, pick_bbox),
        center,
        center_wgs84: point_to_wgs84(source_epsg, center),
        size,
        diagonal_length,
        has_nan,
        has_infinite,
        has_degenerate_triangles,
        degenerate_triangle_count,
        zero_area_triangle_count,
        duplicate_vertex_ratio,
        normal_status,
        transform_status,
        bbox_center_distance,
        bbox_size_ratio,
        bbox_overlap_ratio,
        bbox_tolerance_exceeded,
        mismatch_level,
        outlier_geometry,
        distance_from_scene_center,
        size_percentile: 0.0,
        triangle_density,
        abnormal_aspect_ratio,
        severity_score: 0.0,
        problem_category,
        problem_flags,
        reasons,
    })
}

fn normalize_bbox(mut bbox: [f64; 6]) -> [f64; 6] {
    for axis in 0..3 {
        if bbox[axis + 3] < bbox[axis] {
            bbox.swap(axis, axis + 3);
        }
    }
    bbox
}

fn bbox_size(bbox: [f64; 6]) -> [f64; 3] {
    [
        (bbox[3] - bbox[0]).abs(),
        (bbox[4] - bbox[1]).abs(),
        (bbox[5] - bbox[2]).abs(),
    ]
}

fn bbox_diagonal(bbox: [f64; 6]) -> f64 {
    distance3([bbox[0], bbox[1], bbox[2]], [bbox[3], bbox[4], bbox[5]])
}

fn bbox_volume(bbox: [f64; 6]) -> f64 {
    let size = bbox_size(bbox);
    size[0].max(0.0) * size[1].max(0.0) * size[2].max(0.0)
}

fn bbox_overlap_ratio(a: [f64; 6], b: [f64; 6]) -> f64 {
    let mut overlap_volume = 1.0;
    for axis in 0..3 {
        let min = a[axis].max(b[axis]);
        let max = a[axis + 3].min(b[axis + 3]);
        let overlap = if max > min {
            max - min
        } else if (max - min).abs() <= 1e-9
            && b[axis] >= a[axis] - 1e-9
            && b[axis] <= a[axis + 3] + 1e-9
        {
            0.001
        } else {
            0.0
        };
        overlap_volume *= overlap;
    }
    let union_volume = bbox_volume(a).max(0.001) + bbox_volume(b).max(0.001) - overlap_volume;
    if union_volume <= 0.0 {
        0.0
    } else {
        (overlap_volume / union_volume).clamp(0.0, 1.0)
    }
}

fn aspect_ratio(size: [f64; 3]) -> f64 {
    let max_size = size.iter().copied().fold(0.0_f64, f64::max).max(0.001);
    let min_size = size
        .iter()
        .copied()
        .fold(f64::INFINITY, f64::min)
        .max(0.001);
    max_size / min_size
}

fn distance3(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn max_axis_size_ratio(a: [f64; 3], b: [f64; 3]) -> f64 {
    let mut max_ratio: f64 = 1.0;
    for axis in 0..3 {
        let left = a[axis].abs().max(0.001);
        let right = b[axis].abs().max(0.001);
        max_ratio = max_ratio.max(left / right).max(right / left);
    }
    max_ratio
}

fn mismatch_level(center_distance: f64, size_ratio: f64) -> String {
    if center_distance > 10.0 || size_ratio > 100.0 {
        "critical"
    } else if center_distance > 2.0 || size_ratio > 25.0 {
        "high"
    } else if center_distance > DIAGNOSTIC_CENTER_TOLERANCE_M
        || size_ratio > DIAGNOSTIC_SIZE_RATIO_TOLERANCE
    {
        "medium"
    } else {
        "none"
    }
    .to_string()
}

fn problem_flags(
    has_nan: bool,
    has_infinite: bool,
    degenerate_triangle_count: usize,
    line_too_thin: bool,
    bbox_tolerance_exceeded: bool,
    outlier_geometry: bool,
    transform_status: &str,
    diagonal_length: f64,
    source_diagonal: f64,
    distance_from_scene_center: f64,
    triangle_density: f64,
    abnormal_aspect_ratio: f64,
) -> Vec<String> {
    let mut flags = Vec::new();
    if has_nan {
        flags.push("nan".to_string());
    }
    if has_infinite {
        flags.push("infinite".to_string());
    }
    if degenerate_triangle_count > 0 {
        flags.push("degenerate".to_string());
    }
    if line_too_thin || diagonal_length < DIAGNOSTIC_TINY_AXIS_M {
        flags.push("tiny_bbox".to_string());
    }
    if diagonal_length > source_diagonal * 0.5 || diagonal_length > 500.0 {
        flags.push("huge_bbox".to_string());
    }
    if bbox_tolerance_exceeded {
        flags.push("bbox_mismatch".to_string());
        flags.push("transform_mismatch".to_string());
    }
    if outlier_geometry || distance_from_scene_center > source_diagonal * 0.75 {
        flags.push("far_away".to_string());
    }
    if transform_status != "ok" {
        flags.push("transform_mismatch".to_string());
    }
    if triangle_density > DIAGNOSTIC_HIGH_TRIANGLE_DENSITY {
        flags.push("high_triangle_density".to_string());
    }
    if abnormal_aspect_ratio > 100.0 {
        flags.push("abnormal_aspect_ratio".to_string());
    }
    flags.sort();
    flags.dedup();
    flags
}

fn cleanup_problem_flags(action: PreviewCleanupAction) -> Vec<String> {
    match action {
        PreviewCleanupAction::Skip => vec!["skipped_degenerate".to_string()],
        PreviewCleanupAction::KeepAsPointMarker => vec!["debug_marker".to_string()],
        PreviewCleanupAction::InflateForDebugOnly => vec!["debug_inflated".to_string()],
        PreviewCleanupAction::KeepRaw => Vec::new(),
    }
}

fn severity_score(feature: &GeometryDiagnosticFeature) -> f64 {
    let mut score: f64 = 0.0;
    if feature.has_nan || feature.has_infinite {
        score += 100.0;
    }
    if feature.degenerate_triangle_count > 0 {
        score += 60.0;
    }
    if feature.mismatch_level == "critical" {
        score += 55.0;
    } else if feature.mismatch_level == "high" {
        score += 40.0;
    } else if feature.mismatch_level == "medium" {
        score += 25.0;
    }
    if feature.outlier_geometry {
        score += 45.0;
    }
    if feature.problem_flags.iter().any(|flag| flag == "tiny_bbox") {
        score += 20.0;
    }
    if feature.problem_flags.iter().any(|flag| flag == "huge_bbox") {
        score += 35.0;
    }
    if feature.triangle_density > DIAGNOSTIC_HIGH_TRIANGLE_DENSITY {
        score += 35.0;
    }
    if feature.abnormal_aspect_ratio > 100.0 {
        score += 20.0;
    }
    score.clamp(0.0, 100.0)
}

fn assign_size_percentiles(features: &mut [GeometryDiagnosticFeature]) {
    if features.is_empty() {
        return;
    }
    let mut diagonals: Vec<f64> = features
        .iter()
        .map(|feature| feature.diagonal_length)
        .filter(|value| value.is_finite())
        .collect();
    diagonals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let denom = (diagonals.len().saturating_sub(1)).max(1) as f64;
    for feature in features {
        let rank = diagonals
            .iter()
            .position(|value| *value >= feature.diagonal_length)
            .unwrap_or(diagonals.len().saturating_sub(1));
        feature.size_percentile = (rank as f64 / denom * 100.0).clamp(0.0, 100.0);
    }
}

fn transform_diff_feature(
    feature: &GeometryDiagnosticFeature,
    source_center: [f64; 3],
    normal_centers: &[[f64; 3]],
) -> GeometryTransformDiffFeature {
    let geometry_center = feature.center;
    let pick_center = bbox_center(feature.pick_bbox);
    let center_delta = [
        geometry_center[0] - pick_center[0],
        geometry_center[1] - pick_center[1],
        geometry_center[2] - pick_center[2],
    ];
    let geometry_size = bbox_size(feature.bbox);
    let pick_size = bbox_size(feature.pick_bbox);
    let size_ratio_xyz = [
        safe_ratio(geometry_size[0], pick_size[0]),
        safe_ratio(geometry_size[1], pick_size[1]),
        safe_ratio(geometry_size[2], pick_size[2]),
    ];
    let diagonal_ratio = safe_ratio(
        bbox_diagonal(feature.bbox),
        bbox_diagonal(feature.pick_bbox),
    );
    let nearest_normal_feature_distance = nearest_center_distance(pick_center, normal_centers);
    let source_offset_candidate = if feature.outlier_geometry
        || feature.problem_flags.iter().any(|flag| flag == "far_away")
    {
        if let Some(nearest) = nearest_center(pick_center, normal_centers) {
            Some([
                pick_center[0] - nearest[0],
                pick_center[1] - nearest[1],
                pick_center[2] - nearest[2],
            ])
        } else {
            Some([
                pick_center[0] - source_center[0],
                pick_center[1] - source_center[1],
                pick_center[2] - source_center[2],
            ])
        }
    } else {
        None
    };
    let possible_cause = classify_transform_diff_cause(
        feature,
        center_delta,
        feature.bbox_center_distance,
        geometry_size,
        pick_size,
        size_ratio_xyz,
        diagonal_ratio,
    );

    GeometryTransformDiffFeature {
        feature_id: feature.feature_id,
        source: feature.source_id.clone(),
        source_id: feature.source_id.clone(),
        layer: feature.layer.clone(),
        category: feature.category.clone(),
        geometry_bbox: feature.bbox,
        pick_bbox: feature.pick_bbox,
        geometry_center,
        pick_center,
        center_delta,
        center_distance: feature.bbox_center_distance,
        geometry_size,
        pick_size,
        size_ratio_xyz,
        diagonal_ratio,
        overlap_ratio: feature.bbox_overlap_ratio,
        possible_cause,
        distance_from_scene_center: Some(feature.distance_from_scene_center),
        nearest_normal_feature_distance,
        source_offset_candidate,
    }
}

fn classify_transform_diff_cause(
    feature: &GeometryDiagnosticFeature,
    center_delta: [f64; 3],
    center_distance: f64,
    geometry_size: [f64; 3],
    pick_size: [f64; 3],
    size_ratio_xyz: [f64; 3],
    diagonal_ratio: f64,
) -> String {
    if feature.problem_flags.iter().any(|flag| flag == "tiny_bbox") {
        return "tiny_bbox_noise".to_string();
    }
    if feature.outlier_geometry || feature.problem_flags.iter().any(|flag| flag == "far_away") {
        return "source_offset_missing".to_string();
    }
    if center_delta[0].abs() < 0.25 && center_delta[1].abs() < 0.25 && center_delta[2].abs() > 0.5 {
        return "z_offset".to_string();
    }
    if is_scale_mismatch(size_ratio_xyz, diagonal_ratio) {
        return "scale_mismatch".to_string();
    }
    if looks_like_axis_swap(geometry_size, pick_size) {
        return "axis_swap".to_string();
    }
    if looks_like_sign_flip(center_delta, center_distance) {
        return "sign_flip".to_string();
    }
    if center_distance > DIAGNOSTIC_CENTER_TOLERANCE_M && diagonal_ratio < 2.0 {
        return "local_world_offset".to_string();
    }
    "unknown".to_string()
}

fn safe_ratio(a: f64, b: f64) -> f64 {
    let left = a.abs().max(0.001);
    let right = b.abs().max(0.001);
    left / right
}

fn is_scale_mismatch(size_ratio_xyz: [f64; 3], diagonal_ratio: f64) -> bool {
    let avg = (size_ratio_xyz[0] + size_ratio_xyz[1] + size_ratio_xyz[2]) / 3.0;
    let spread = size_ratio_xyz
        .iter()
        .map(|ratio| (ratio - avg).abs())
        .fold(0.0_f64, f64::max);
    (diagonal_ratio > 1.5 || diagonal_ratio < 0.67) && spread < avg.abs().max(1.0) * 0.35
}

fn looks_like_axis_swap(geometry_size: [f64; 3], pick_size: [f64; 3]) -> bool {
    let direct_error = axis_size_error(geometry_size, pick_size);
    let swaps = [
        [pick_size[1], pick_size[0], pick_size[2]],
        [pick_size[2], pick_size[1], pick_size[0]],
        [pick_size[0], pick_size[2], pick_size[1]],
    ];
    swaps
        .iter()
        .any(|candidate| axis_size_error(geometry_size, *candidate) < direct_error * 0.5)
}

fn axis_size_error(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3)
        .map(|axis| (a[axis].abs().max(0.001) - b[axis].abs().max(0.001)).abs())
        .sum()
}

fn looks_like_sign_flip(center_delta: [f64; 3], center_distance: f64) -> bool {
    center_distance > 1.0
        && center_delta
            .iter()
            .filter(|delta| delta.abs() > DIAGNOSTIC_CENTER_TOLERANCE_M)
            .count()
            == 1
}

fn nearest_center(point: [f64; 3], centers: &[[f64; 3]]) -> Option<[f64; 3]> {
    centers.iter().copied().min_by(|a, b| {
        distance3(point, *a)
            .partial_cmp(&distance3(point, *b))
            .unwrap_or(std::cmp::Ordering::Equal)
    })
}

fn nearest_center_distance(point: [f64; 3], centers: &[[f64; 3]]) -> Option<f64> {
    nearest_center(point, centers).map(|center| distance3(point, center))
}

fn bbox_inside_with_margin(container: [f64; 6], bbox: [f64; 6], margin: f64) -> bool {
    bbox[0] >= container[0] - margin
        && bbox[1] >= container[1] - margin
        && bbox[2] >= container[2] - margin
        && bbox[3] <= container[3] + margin
        && bbox[4] <= container[4] + margin
        && bbox[5] <= container[5] + margin
}

fn bbox_to_wgs84(source_epsg: u32, bbox: [f64; 6]) -> Option<[f64; 6]> {
    let p0 = project_to_wgs84(source_epsg, bbox[0], bbox[1]).ok()?;
    let p1 = project_to_wgs84(source_epsg, bbox[3], bbox[4]).ok()?;
    Some([
        p0.lon_deg.min(p1.lon_deg),
        p0.lat_deg.min(p1.lat_deg),
        bbox[2],
        p0.lon_deg.max(p1.lon_deg),
        p0.lat_deg.max(p1.lat_deg),
        bbox[5],
    ])
}

fn point_to_wgs84(source_epsg: u32, point: [f64; 3]) -> Option<[f64; 3]> {
    let p = project_to_wgs84(source_epsg, point[0], point[1]).ok()?;
    Some([p.lon_deg, p.lat_deg, point[2]])
}

fn append_preview_box(
    mesh: &mut Mesh,
    bbox: [f64; 6],
    origin: [f64; 3],
    batch_id: u16,
    color: [f32; 4],
) {
    let corners = [
        local_point([bbox[0], bbox[1], bbox[2]], origin),
        local_point([bbox[3], bbox[1], bbox[2]], origin),
        local_point([bbox[3], bbox[4], bbox[2]], origin),
        local_point([bbox[0], bbox[4], bbox[2]], origin),
        local_point([bbox[0], bbox[1], bbox[5]], origin),
        local_point([bbox[3], bbox[1], bbox[5]], origin),
        local_point([bbox[3], bbox[4], bbox[5]], origin),
        local_point([bbox[0], bbox[4], bbox[5]], origin),
    ];
    let faces = [
        ([0, 1, 2, 3], [0.0, 0.0, -1.0]),
        ([4, 7, 6, 5], [0.0, 0.0, 1.0]),
        ([0, 4, 5, 1], [0.0, -1.0, 0.0]),
        ([1, 5, 6, 2], [1.0, 0.0, 0.0]),
        ([2, 6, 7, 3], [0.0, 1.0, 0.0]),
        ([3, 7, 4, 0], [-1.0, 0.0, 0.0]),
    ];
    for (indices, normal) in faces {
        append_triangle(
            mesh,
            corners[indices[0]],
            corners[indices[1]],
            corners[indices[2]],
            normal,
            batch_id,
            color,
        );
        append_triangle(
            mesh,
            corners[indices[0]],
            corners[indices[2]],
            corners[indices[3]],
            normal,
            batch_id,
            color,
        );
    }
}

fn append_triangle(
    mesh: &mut Mesh,
    a: [f64; 3],
    b: [f64; 3],
    c: [f64; 3],
    normal: [f64; 3],
    batch_id: u16,
    color: [f32; 4],
) {
    for point in [a, b, c] {
        mesh.positions.push(point);
        mesh.normals.push(normal);
        mesh.colors.push(color);
        mesh.batch_ids.push(batch_id);
        mesh.item_ids.push(0);
        mesh.bounds.include(Vec3::new(point[0], point[1], point[2]));
    }
}

fn local_point(point: [f64; 3], origin: [f64; 3]) -> [f64; 3] {
    [
        point[0] - origin[0],
        point[1] - origin[1],
        point[2] - origin[2],
    ]
}

fn read_geometry_preview_features(
    conn: &Connection,
    source_id: &str,
) -> Result<Vec<GeometryPreviewFeature>> {
    let mut stmt = conn.prepare(
        "SELECT e.fid, e.source_id, COALESCE(e.layer, ''), COALESCE(e.geometry_type, ''),
                b.min_x, b.min_y, b.min_z, b.max_x, b.max_y, b.max_z
         FROM entities e
         JOIN entity_bboxes b ON b.source_id = e.source_id AND b.fid = e.fid
         WHERE e.source_id = ?1
         ORDER BY e.fid",
    )?;
    let rows = stmt.query_map(params![source_id], |row| {
        Ok(GeometryPreviewFeature {
            feature_id: row.get(0)?,
            source_id: row.get(1)?,
            layer: row.get(2)?,
            geometry_type: row.get(3)?,
            bbox: [
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
                row.get(7)?,
                row.get(8)?,
                row.get(9)?,
            ],
        })
    })?;
    let mut features = Vec::new();
    for row in rows {
        features.push(row?);
    }
    Ok(features)
}

fn read_geometry_wkt_cache(
    conn: &Connection,
    source_ids: &[String],
) -> Result<BTreeMap<(String, i64), String>> {
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'entity_geometry')",
        [],
        |row| row.get(0),
    )?;
    if !exists {
        return Ok(BTreeMap::new());
    }

    let mut cache = BTreeMap::new();
    let mut stmt = conn.prepare(
        "SELECT source_id, fid, geometry_wkt
         FROM entity_geometry
         WHERE source_id = ?1 AND geometry_wkt IS NOT NULL AND TRIM(geometry_wkt) <> ''
         ORDER BY fid",
    )?;
    for source_id in source_ids {
        let rows = stmt.query_map(params![source_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (source_id, fid, wkt) = row?;
            cache.insert((source_id, fid), wkt);
        }
    }
    Ok(cache)
}

fn write_geometry_preview_variants(
    preview_dir: &Path,
    origin_epsg3826: [f64; 3],
    origin_wgs84: [f64; 3],
    model_matrix: [f64; 16],
    features: &[GeometryPreviewFeature],
    semantic_rules: &SemanticRulesConfig,
    wkt_cache: &BTreeMap<(String, i64), String>,
) -> Result<()> {
    for material_mode in [
        PreviewMaterialMode::Category,
        PreviewMaterialMode::Source,
        PreviewMaterialMode::Plain,
    ] {
        for line_width_mode in [PreviewLineWidthMode::Wide, PreviewLineWidthMode::Thin] {
            if material_mode == PreviewMaterialMode::Category
                && line_width_mode == PreviewLineWidthMode::Wide
            {
                continue;
            }
            let options = GeometryPreviewBuildOptions {
                geometry_wkt_cache: wkt_cache.clone(),
                line_width_mode,
                material_mode,
            };
            let variant = build_hybrid_geometry_preview_with_semantic_rules(
                "*",
                origin_epsg3826,
                origin_wgs84,
                model_matrix,
                features,
                semantic_rules,
                &options,
            )?;
            let suffix = preview_variant_suffix(material_mode, line_width_mode);
            let raw_name = format!("raw_{suffix}.glb");
            let tile_name = format!("tile_{suffix}.glb");
            let tileset_name = format!("tileset_{suffix}.json");
            fs::write(preview_dir.join(&raw_name), &variant.glb)
                .with_context(|| format!("寫入 {raw_name} 失敗"))?;
            fs::write(preview_dir.join(&tile_name), &variant.glb)
                .with_context(|| format!("寫入 {tile_name} 失敗"))?;
            fs::write(
                preview_dir.join(&tileset_name),
                serde_json::to_vec_pretty(&build_geometry_preview_tileset_json_with_uri(
                    variant.report.model_matrix,
                    variant.report.local_bbox,
                    &tile_name,
                ))?,
            )
            .with_context(|| format!("寫入 {tileset_name} 失敗"))?;
        }
    }
    Ok(())
}

fn read_source_percentile_bbox(conn: &Connection, source_id: &str) -> Result<Option<[f64; 6]>> {
    let text: Option<String> = conn
        .query_row(
            "SELECT percentile_bbox_json FROM source_stats WHERE source_id = ?1",
            params![source_id],
            |row| row.get(0),
        )
        .optional()?;
    let Some(text) = text else {
        return Ok(None);
    };
    if text.trim().is_empty() || text.trim() == "null" {
        return Ok(None);
    }
    Ok(Some(serde_json::from_str(&text)?))
}

fn read_approval_manifests(path: &Path) -> Result<ApprovalManifests> {
    Ok(ApprovalManifests {
        approved: read_approval_manifest(&path.join("approved_sources.json"))?,
        rejected: read_approval_manifest(&path.join("rejected_sources.json"))?,
        needs_review: read_approval_manifest(&path.join("needs_review_sources.json"))?,
    })
}

fn read_approval_manifest(path: &Path) -> Result<ApprovalManifest> {
    read_json(path)
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T> {
    serde_json::from_slice(
        &fs::read(path).with_context(|| format!("讀取 JSON 失敗：{}", path.display()))?,
    )
    .with_context(|| format!("解析 JSON 失敗：{}", path.display()))
}

fn bbox_center(bbox: [f64; 6]) -> [f64; 3] {
    [
        (bbox[0] + bbox[3]) * 0.5,
        (bbox[1] + bbox[4]) * 0.5,
        (bbox[2] + bbox[5]) * 0.5,
    ]
}

fn merge_bboxes(bboxes: &[[f64; 6]]) -> Option<[f64; 6]> {
    let mut iter = bboxes.iter();
    let first = *iter.next()?;
    let mut merged = first;
    for bbox in iter {
        merged[0] = merged[0].min(bbox[0]);
        merged[1] = merged[1].min(bbox[1]);
        merged[2] = merged[2].min(bbox[2]);
        merged[3] = merged[3].max(bbox[3]);
        merged[4] = merged[4].max(bbox[4]);
        merged[5] = merged[5].max(bbox[5]);
    }
    Some(merged)
}

fn bounds_to_bbox(bounds: Bounds) -> [f64; 6] {
    [
        bounds.min.x,
        bounds.min.y,
        bounds.min.z,
        bounds.max.x,
        bounds.max.y,
        bounds.max.z,
    ]
}

fn chrono_like_now() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| format!("unix:{}", duration.as_secs()))
        .unwrap_or_else(|_| "unix:0".to_string())
}

trait OptionalRow<T> {
    fn optional(self) -> rusqlite::Result<Option<T>>;
}

impl<T> OptionalRow<T> for rusqlite::Result<T> {
    fn optional(self) -> rusqlite::Result<Option<T>> {
        match self {
            Ok(value) => Ok(Some(value)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(err) => Err(err),
        }
    }
}
