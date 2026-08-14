# Hybrid Normal Converter Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (- [ ]) syntax for tracking.

**Goal:** Add an optional, generic per-IFC global_id override file that emits a hybrid GLB/3D Tiles variant: selected features use full smoothing and every other feature remains flat.

**Architecture:** The Rust converter reads only a versioned JSON file and never learns project names, DGN paths, object family names, SQLite, or MariaDB. It resolves entries against current IFC metadata, writes an audit report, then passes selected tile-local batch IDs to a selective smoothing primitive. Flat, 90-degree, and full-smooth diagnostic outputs retain their names and behavior.

**Tech Stack:** Rust 2024, serde/serde_json, clap, existing Mesh/GLB/B3DM writers, static Cesium and Three.js sample viewers, PowerShell verification.

## Implementation Status (2026-08-14)

- Tasks 1–3 and Task 5 are implemented and verified, including a separate real-input smoke conversion.
- Task 4 is intentionally deferred: the user requested hybrid data output first, so the existing viewer and edge-line branch remain unchanged until the rendered result has been reviewed.

## Global Constraints

- The converter stays project-neutral; no DJB, customer directory, DGN file name, or object-family rule may appear in src.
- The default profile is flat; only explicitly matched, enabled full_smooth entries affect hybrid output.
- A missing, duplicate, or ambiguous global_id never silently smooths a feature.
- Full smoothing remains isolated by feature batch ID so adjacent objects cannot average normals together.
- Existing tileset.json, tileset_smooth_90.json, and tileset_smooth.json remain backward compatible.
- Hybrid artifacts are written only when at least one enabled override resolves exactly once.
- Preserve existing file encodings; run Rust formatting only on Rust files and update history.md.

---

## File Structure

- Create: src/normal_overrides.rs — JSON contract, validation, exact-match report, and selection resolution.
- Create: config/normal_overrides.example.json — generic contract example; no source path or project label.
- Modify: src/lib.rs — exports the override module.
- Modify: src/main.rs — adds --normal-overrides <path> and maps it to ConvertOptions.
- Modify: src/convert.rs — resolves metadata and writes hybrid GLB/tileset/report.
- Modify: src/geometry.rs — adds batch-selective full smoothing.
- Modify: tests/core.rs — validation, no-cross-batch smoothing, match statuses, and artifact tests.
- Modify: out/DJB-M-SU-_/three_viewer_common.js and the three adjacent HTML files — optional fourth tileset UI.
- Modify: tools/verify_index_page.ps1 — hybrid static checks and portable root fix.
- Modify: README.md, 使用方式.md, history.md — public workflow and decision record.

### Task 1: Add the JSON contract and CLI option

**Files:**
- Create: src/normal_overrides.rs
- Create: config/normal_overrides.example.json
- Modify: src/lib.rs
- Modify: src/main.rs
- Modify: src/convert.rs
- Modify: tests/core.rs

**Interfaces:**
- Produces NormalOverrideConfig::load(path: &Path) -> Result<NormalOverrideConfig>.
- Produces NormalOverrideConfig::resolve(features: &[FeatureMetadata]) -> NormalOverrideResolution.
- Adds ConvertOptions.normal_overrides: Option<PathBuf>.

- [ ] **Step 1: Write failing contract tests**

Add to tests/core.rs:

~~~rust
use ifc_to_3dtiles::normal_overrides::NormalOverrideConfig;

#[test]
fn normal_override_config_accepts_only_flat_default_and_unique_full_smooth_ids() {
    let config = NormalOverrideConfig::from_json(r#"{
      "schema_version": 1,
      "default_profile": "flat",
      "overrides": [{"global_id":"0A12345678901234567890","profile":"full_smooth"}]
    }"#).expect("valid config");

    assert_eq!(config.schema_version, 1);
    assert_eq!(config.overrides.len(), 1);
    assert!(NormalOverrideConfig::from_json(r#"{
      "schema_version":1,"default_profile":"full_smooth","overrides":[]
    }"#).is_err());
    assert!(NormalOverrideConfig::from_json(r#"{
      "schema_version":1,"default_profile":"flat","overrides":[
        {"global_id":"0A12345678901234567890","profile":"full_smooth"},
        {"global_id":"0A12345678901234567890","profile":"full_smooth"}
      ]
    }"#).is_err());
}
~~~

- [ ] **Step 2: Run the test to verify failure**

~~~powershell
& "$env:USERPROFILE\.cargo\bin\cargo.exe" test normal_override_config_accepts --test core
~~~

Expected: compilation fails because normal_overrides does not exist.

- [ ] **Step 3: Implement the contract**

Create src/normal_overrides.rs:

~~~rust
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NormalOverrideConfig {
    pub schema_version: u32,
    pub default_profile: DefaultNormalProfile,
    pub overrides: Vec<NormalOverrideEntry>,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DefaultNormalProfile { Flat }

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NormalOverrideEntry {
    pub global_id: String,
    pub profile: OverrideNormalProfile,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OverrideNormalProfile { FullSmooth }
~~~

Implement from_json(text: &str) -> Result<NormalOverrideConfig> and load(path: &Path) -> Result<NormalOverrideConfig>; both call validate(). Require schema_version == 1, a trimmed non-empty GlobalId identifier, and no repeated GlobalId whether enabled or disabled. Do not require 22 characters because current export fixtures and non-standard delivery files can contain other non-empty identifiers. Return an anyhow error naming the invalid field. Update the Step 1 test to call NormalOverrideConfig::from_json for both accepted and rejected payloads.

Add pub mod normal_overrides; to src/lib.rs. Add normal_overrides: Option<PathBuf> to ConvertOptions and use this exact clap field in src/main.rs:

~~~rust
#[arg(long, value_name = "PATH", help = "Optional versioned GlobalId full-smooth override JSON")]
normal_overrides: Option<PathBuf>,
~~~

Write config/normal_overrides.example.json:

~~~json
{
  "schema_version": 1,
  "default_profile": "flat",
  "overrides": [
    {
      "global_id": "0000000000000000000000",
      "profile": "full_smooth",
      "enabled": true
    }
  ]
}
~~~

The example GlobalId is syntactically valid but intentionally does not identify a real project object.

- [ ] **Step 4: Run the test to verify pass**

~~~powershell
& "$env:USERPROFILE\.cargo\bin\cargo.exe" test normal_override_config_accepts --test core
~~~

Expected: PASS.

- [ ] **Step 5: Commit**

~~~powershell
git add src/normal_overrides.rs src/lib.rs src/main.rs src/convert.rs config/normal_overrides.example.json tests/core.rs
git commit -m "feat: add generic normal override contract"
~~~

### Task 2: Add selective, batch-isolated full smoothing

**Files:**
- Modify: src/geometry.rs
- Modify: tests/core.rs

**Interfaces:**
- Produces Mesh::with_smoothed_normals_for_batches(&self, tolerance: f64, angle_deg: f64, selected_batches: &HashSet<u16>) -> Mesh.
- Preserves every unselected normal byte-for-byte.

- [ ] **Step 1: Write the failing mesh test**

Add to tests/core.rs:

~~~rust
#[test]
fn selective_full_smoothing_changes_only_the_selected_feature_batch() {
    let mut mesh = Mesh::new();
    mesh.positions = vec![
        [0.0,0.0,0.0], [1.0,0.0,0.0], [0.0,1.0,0.0],
        [0.0,0.0,0.0], [0.0,1.0,0.0], [0.0,0.0,1.0],
        [3.0,0.0,0.0], [4.0,0.0,0.0], [3.0,1.0,0.0],
        [3.0,0.0,0.0], [3.0,1.0,0.0], [3.0,0.0,1.0],
    ];
    mesh.normals = vec![
        [0.0,0.0,1.0], [0.0,0.0,1.0], [0.0,0.0,1.0],
        [1.0,0.0,0.0], [1.0,0.0,0.0], [1.0,0.0,0.0],
        [0.0,0.0,1.0], [0.0,0.0,1.0], [0.0,0.0,1.0],
        [1.0,0.0,0.0], [1.0,0.0,0.0], [1.0,0.0,0.0],
    ];
    mesh.colors = vec![[1.0, 1.0, 1.0, 1.0]; 12];
    mesh.batch_ids = vec![0,0,0,0,0,0,1,1,1,1,1,1];

    let selected = std::collections::HashSet::from([0_u16]);
    let hybrid = mesh.with_smoothed_normals_for_batches(1e-6, 180.0, &selected);

    assert_ne!(hybrid.normals[0], mesh.normals[0]);
    assert_eq!(&hybrid.normals[6..12], &mesh.normals[6..12]);
}
~~~

- [ ] **Step 2: Run the test to verify failure**

~~~powershell
& "$env:USERPROFILE\.cargo\bin\cargo.exe" test selective_full_smoothing_changes --test core
~~~

Expected: compilation fails because with_smoothed_normals_for_batches does not exist.

- [ ] **Step 3: Implement the selective method**

Add beside with_smoothed_normals_by_position_angle in src/geometry.rs:

~~~rust
pub fn with_smoothed_normals_for_batches(
    &self,
    tolerance: f64,
    angle_deg: f64,
    selected_batches: &HashSet<u16>,
) -> Self {
    if selected_batches.is_empty() {
        return self.clone();
    }
    // Reuse the existing (batch, rounded position) grouping and full-angle
    // averaging loop; only assign an averaged normal for selected batch IDs.
}
~~~

Reuse the existing tolerance, group key (batch_id, x, y, z), angle calculation, weighted accumulation, and normalization. Do not call with_surface_aware_smoothed_normals and do not remove existing smoothing methods.

- [ ] **Step 4: Run focused regression tests**

~~~powershell
& "$env:USERPROFILE\.cargo\bin\cargo.exe" test selective_full_smoothing_changes --test core
& "$env:USERPROFILE\.cargo\bin\cargo.exe" test smooth_normals --test core
~~~

Expected: PASS; existing same-batch isolation remains true.

- [ ] **Step 5: Commit**

~~~powershell
git add src/geometry.rs tests/core.rs
git commit -m "feat: smooth selected normal batches only"
~~~

### Task 3: Resolve GlobalIds and write hybrid output plus audit report

**Files:**
- Modify: src/normal_overrides.rs
- Modify: src/convert.rs
- Modify: tests/core.rs

**Interfaces:**
- Produces normal_override_match_report.json with statuses matched, missing, ambiguous, and disabled.
- Produces tiles_hybrid, tileset_hybrid.json, and <stem>_hybrid.glb only if at least one enabled GlobalId resolves exactly once.

- [ ] **Step 1: Write failing conversion tests**

Use revit_like_ifc_cable_swept_solid() in tests/core.rs. Extract its IFCROOT GlobalId into selected_id, then write this temp config:

~~~rust
let config_text = format!(r#"{{
  "schema_version":1,"default_profile":"flat","overrides":[
    {{"global_id":"{selected_id}","profile":"full_smooth"}},
    {{"global_id":"0000000000000000000000","profile":"full_smooth"}}
  ]
}}"#);
std::fs::write(&config, config_text).expect("config");
~~~

Pass normal_overrides: Some(config) to ConvertOptions. Assert the output has tileset_hybrid.json, tiles_hybrid/tile_0000.b3dm, revit_cable_hybrid.glb, and normal_override_match_report.json. Parse the report and assert summary.matched == 1 and summary.missing == 1.

Add a second test with normal_overrides: None. It must preserve the three existing tilesets and have neither tileset_hybrid.json nor normal_override_match_report.json.

- [ ] **Step 2: Run the tests to verify failure**

~~~powershell
& "$env:USERPROFILE\.cargo\bin\cargo.exe" test normal_overrides_write_hybrid --test core
& "$env:USERPROFILE\.cargo\bin\cargo.exe" test conversion_without_normal_overrides --test core
~~~

Expected: failure because no hybrid writer or report exists.

- [ ] **Step 3: Implement resolution records**

Add these serializable public records to src/normal_overrides.rs:

~~~rust
#[derive(Debug, Serialize)]
pub struct NormalOverrideMatchReport {
    pub schema_version: u32,
    pub config_file: String,
    pub summary: NormalOverrideMatchSummary,
    pub entries: Vec<NormalOverrideMatchEntry>,
}

#[derive(Debug, Serialize)]
pub struct NormalOverrideMatchEntry {
    pub global_id: String,
    pub profile: String,
    pub status: NormalOverrideMatchStatus,
    pub matched_feature_count: usize,
}
~~~

NormalOverrideMatchStatus is exactly matched, missing, ambiguous, or disabled. Disabled entries are reported but excluded. Resolve zero current features as missing, one as selected, and two-or-more as ambiguous and excluded. Write the report whenever the CLI option was supplied, including zero resolved matches.

- [ ] **Step 4: Implement hybrid file generation**

In src/convert.rs make these concrete changes:

1. Resolve the loaded config after FeatureMetadata creation and before output directories are created.
2. Add hybrid_children: Vec<TileJson> to TileWriteResult.
3. Create tiles_hybrid only when selected_global_ids is nonempty.
4. Extend write_tiles and write_tile_outputs with Option<&Path> hybrid_tiles_dir and &HashSet<String> selected_global_ids.
5. For each tile, build selected_batch_ids from metadata where global_id is selected, call with_smoothed_normals_for_batches(1e-6, 180.0, &selected_batch_ids), write the B3DM to tiles_hybrid, and add URI tiles_hybrid/<filename>.
6. Write tileset_hybrid.json from hybrid_children.
7. In write_standalone_glbs derive selected feature-order batches and write <stem>_hybrid.glb with extras normalMode: hybrid_full_smooth.
8. Add hybrid_tile_count and normal_override_matched_count to ConversionReport without renaming an existing field.

Do not create an empty hybrid directory or tileset when every entry is missing, ambiguous, or disabled.

- [ ] **Step 5: Run focused and regression tests**

~~~powershell
& "$env:USERPROFILE\.cargo\bin\cargo.exe" test normal_overrides_write_hybrid --test core
& "$env:USERPROFILE\.cargo\bin\cargo.exe" test conversion_without_normal_overrides --test core
& "$env:USERPROFILE\.cargo\bin\cargo.exe" test revit_like_ifc_wall_converts_to_flat_and_smooth_glb_with_metadata --test core
~~~

Expected: PASS; the existing fixture still produces its three legacy representations.

- [ ] **Step 6: Commit**

~~~powershell
git add src/normal_overrides.rs src/convert.rs tests/core.rs
git commit -m "feat: emit hybrid normal tiles from GlobalId overrides"
~~~

### Task 4: Expose optional hybrid mode in sample viewers

**Files:**
- Modify: out/DJB-M-SU-_/three_viewer_common.js
- Modify: out/DJB-M-SU-_/index.html
- Modify: out/DJB-M-SU-_/index_three.html
- Modify: out/DJB-M-SU-_/index_maplibre_three.html
- Modify: tools/verify_index_page.ps1

**Interfaces:**
- Produces discoverTilesetOptions() with three legacy options plus label 混合 only after a successful fetch.
- normalModeSlider maximum is options.length - 1, not a fixed 3.

- [ ] **Step 1: Write failing static assertions**

Add these checks to tools/verify_index_page.ps1:

~~~powershell
@{ Name = "混合法線 tileset"; Pattern = "tileset_hybrid.json" }
@{ Name = "混合法線選項"; Pattern = 'label: "混合"' }
@{ Name = "動態法線滑桿上限"; Pattern = "normalModeSlider.max = String(options.length - 1)" }
@{ Name = "法線 options 探測"; Pattern = "discoverTilesetOptions" }
~~~

Run the verifier with explicit viewer and project roots. New checks fail before implementation; record the existing stale buildBaseSelectionStyle check separately.

- [ ] **Step 2: Implement optional discovery**

Replace immutable TILESET_OPTIONS use with a three-option LEGACY_TILESET_OPTIONS baseline and this function:

~~~javascript
async function discoverTilesetOptions() {
  const options = [...LEGACY_TILESET_OPTIONS];
  try {
    const response = await fetch("./tileset_hybrid.json", { cache: "no-store" });
    if (response.ok) options.push({ label: "混合", url: "./tileset_hybrid.json" });
  } catch (_) {
    // Hybrid output is optional.
  }
  return options;
}
~~~

Store it as state.tilesetOptions before bindToolbar. Replace every TILESET_OPTIONS read with state.tilesetOptions. Set normalModeSlider.max = String(options.length - 1), clamp its current value, then load flat. Retain max="2" in HTML as a no-JavaScript fallback.

- [ ] **Step 3: Repair portable viewer verification**

In tools/verify_index_page.ps1 derive default ProjectRoot from $PSScriptRoot, retaining explicit parameter overrides. Replace stale buildBaseSelectionStyle with setFocusEnabled(false), applySelectionStyle, and clearFocusDisplay checks.

- [ ] **Step 4: Run viewer verification**

~~~powershell
pwsh -NoProfile -ExecutionPolicy Bypass -File .\tools\verify_index_page.ps1 -ViewerDir .\out\html_template -ProjectRoot .
~~~

Expected: static checks pass and include optional hybrid support. If html_template is not the generated viewer directory, use its actual path explicitly and retain that path in the test output.

- [ ] **Step 5: Commit**

~~~powershell
git add out/DJB-M-SU-_/three_viewer_common.js out/DJB-M-SU-_/index.html out/DJB-M-SU-_/index_three.html out/DJB-M-SU-_/index_maplibre_three.html tools/verify_index_page.ps1
git commit -m "feat: expose optional hybrid normal tileset"
~~~

### Task 5: Document and verify the complete workflow

**Files:**
- Modify: README.md
- Modify: 使用方式.md
- Modify: history.md
- Verify: config/normal_overrides.example.json, tests/core.rs, tools/verify_index_page.ps1

- [ ] **Step 1: Document input and output**

Add this command to README.md and 使用方式.md as a single line:

~~~powershell
.\target\release\ifc_to_3dtiles.exe --input .\DJB-M-SU-監測.ifc --output .\out --normal-mode both --normal-overrides .\normal-overrides.json --overwrite
~~~

Explain that the input contains current-IFC GlobalIds only. It adds tileset_hybrid.json, tiles_hybrid, <name>_hybrid.glb, and normal_override_match_report.json only for an exact enabled match. Missing and ambiguous entries remain flat.

- [ ] **Step 2: Record the decision**

Append the converter contract and verification results to history.md. State that core consumes only resolved GlobalId JSON and has no project registry knowledge.

- [ ] **Step 3: Format and run the full suite**

~~~powershell
& "$env:USERPROFILE\.cargo\bin\cargo.exe" fmt --check
& "$env:USERPROFILE\.cargo\bin\cargo.exe" test
git -c core.whitespace=cr-at-eol diff --check
~~~

Expected: formatter, all tests, and whitespace check PASS.

- [ ] **Step 4: Perform an isolated real-input smoke test**

Use a unique empty output root and a reviewed temporary override JSON. Verify:

~~~powershell
Get-Content .\out-hybrid-smoke\DJB-M-SU-監測\normal_override_match_report.json -Encoding utf8
Get-ChildItem .\out-hybrid-smoke\DJB-M-SU-監測\tiles_hybrid\*.b3dm
~~~

Expected: every supplied GlobalId appears in the report, only exact matches are matched, and existing client output is not overwritten.

- [ ] **Step 5: Commit**

~~~powershell
git add README.md 使用方式.md history.md
git commit -m "docs: explain hybrid normal override workflow"
~~~

## Self-Review

- Spec coverage: Tasks 1-3 implement generic JSON, exact matching, flat fallback, batch isolation, hybrid GLB/tileset, and audit reporting. Task 4 preserves legacy viewer modes. Task 5 documents and runs all required verification.
- Placeholder scan: every task names files, commands, public types, output artifacts, and transition rules.
- Type consistency: NormalOverrideConfig, normal_overrides, with_smoothed_normals_for_batches, normal_override_match_report.json, tiles_hybrid, and tileset_hybrid.json have identical spelling throughout.
