# IFC / RVT to GLB and Cesium 3D Tiles

Rust CLI for converting IFC2X3 models into standalone GLB plus Cesium 3D Tiles 1.0 (`tileset.json` + `.b3dm`). RVT input is supported through a Revit add-in bridge that exports IFC with Autodesk's Revit IFC exporter first.

目前目標是先把 `DJB-M-SU-_.ifc` 這類 AECOsim IFC2X3 橋梁模型穩定轉出可在 CesiumJS 載入、可點選、保留屬性、顏色正常的 3D Tiles。這不是完整通用 IFC kernel。

## Features

- STEP/IFC2X3 indexing parser, focused on AECOsim/Revit `FacetedBrep` / `MappedRepresentation` / circle-profile `SweptSolid`.
- RVT -> IFC -> GLB orchestration for local Revit 2025 / 2026 / 2027.
- Product metadata to Batch Table: IFC id、GlobalId、類型、名稱、樓層、群組、style、顏色、Pset JSON。
- IFC style color extraction with fallback report.
- Standalone `<name>_flat.glb` / `<name>_smooth.glb` with glTF `extras` metadata and metadata file pointer. When `--normal-mode both` is used, `<name>_smooth_full.glb` is also written as a diagnostic-only full smooth output.
- `metadata.json` and `unsupported_geometry_report.json` beside generated tiles.
- IFC info export beside generated tiles: `ifc_info.html`, `ifc_info.json`, `ifc_products.csv`, `ifc_properties.csv`, `ifc_geometry_items.csv`，含 WGS84 座標範圍與 Easymap 小地圖定位。
- EPSG:3825 / 3826 / 3827 / 3828 / 4326 / 3857 to WGS84/ECEF georeferencing via `proj4rs`.
- Root ENU-to-ECEF transform with local float32 geometry.
- Spatial tiling with configurable feature / triangle limits.
- Flat, surface-aware smart smooth, and diagnostic full smooth normal outputs. BIM default smoothing is curve-aware: curved faces are smoothed, structural edges stay sharp.
- Cesium demo viewer: select, focus display, explode, move-out pad, measurement, basemap switching, render scale control.
- Three.js comparison viewers:
  - pure Three.js + `3d-tiles-renderer`
  - MapLibre GL JS + Three.js custom layer + `3d-tiles-renderer`
- CAD inspect pipeline for DWG delivery:
  - ODA File Converter 27.1 baseline
  - DWG -> ACAD2000 / DXF
  - OGR entity-level geometry inspect
  - JSON reports plus SQLite inspect DB
  - Static Phase 1D review report for quarantine / duplicate QA
  - Phase 1G spatial QA manifest and Cesium interaction overlay for AOI、duplicate、outlier review

## Repository Policy

Git 只收可維護的 source / test / tool / doc：

- `src/`
- `tests/`
- `tools/`
- `Cargo.toml`
- `Cargo.lock`
- `out/DJB-M-SU-_/index.html`
- `out/DJB-M-SU-_/index_three.html`
- `out/DJB-M-SU-_/index_maplibre_three.html`
- `out/DJB-M-SU-_/three_viewer_common.js`
- docs and license

不收大型或可再生資料：

- `*.ifc`
- `target/`
- `out/**` generated tiles, tilesets, reports
- local `Cesium-1.141` distribution
- local Three / MapLibre / 3d-tiles-renderer `vendor/`

`DJB-M-SU-_.ifc` 目前約 117MB，且可能含專案資料，不進 git。需要轉檔時放在專案根目錄或另外指定路徑即可。

## Quick Start

```powershell
cd C:\Users\stw_s\Desktop\ifc_to_3dtiles
cargo build --release

.\target\release\ifc_to_3dtiles.exe `
  --input .\DJB-M-SU-_.ifc `
  --output .\out `
  --source-epsg 3826 `
  --tile-max-features 50 `
  --tile-max-triangles 20000 `
  --normal-mode both `
  --smooth-angle-deg 90 `
  --overwrite
```

注意：`--output` 請填 parent folder，例如 `.\out`。程式會自動建立 `out\<ifc-name>\`。如果填 `out\DJB-M-SU-_`，會變成 `out\DJB-M-SU-_\DJB-M-SU-_`。

預設 tiling 目標偏向互動載入：`--tile-max-triangles 20000` 約落在 2-3MB 級距。若單一 IFC product 本身超過 triangle budget，converter 會再按 triangle chunk 拆成多個 b3dm；這只是分包，不會減面或降低畫質。

法線輸出說明：

- `tileset.json` / `tiles\`：flat shading，保留所有三角面。
- `tileset_smooth_90.json` / `tiles_smooth_90\`：正式預設的智慧平滑；同一連續曲面內加權平滑，頂面/側面、牆角、樓板邊界等硬邊保留。
- `tileset_smooth.json` / `tiles_smooth\`：全域 full smooth 診斷輸出，只用來比較法線問題，不建議當 BIM 正式視覺。
- `--normal-overrides .\normal-overrides.json`：可額外產生混合法線輸出。預設仍是 flat，設定檔中精確命中的目前 IFC `global_id` 才會全平滑；會產生 `tileset_hybrid.json`、`tiles_hybrid\`、`<name>_hybrid.glb` 和 `normal_override_match_report.json`。未命中、重複命中或停用的規則一律維持 flat。
- 圓形擠出不再固定 24 段，會依半徑與視覺誤差在 24 / 48 / 64 段間選擇，避免曲面太粗或 3D Tiles 無限制變肥。

混合法線設定檔可由 [config/normal_overrides.example.json](config/normal_overrides.example.json) 複製後維護；它只接受本次 IFC snapshot 的 `global_id`，不放 DGN 路徑、構件名稱或專案規則。範例的 ID 是刻意不會命中的 placeholder：

```powershell
.\target\release\ifc_to_3dtiles.exe --input .\DJB-M-SU-監測.ifc --output .\out --normal-mode both --normal-overrides .\normal-overrides.json --overwrite
```

這一期只輸出 hybrid 資料，既有 viewer 維持三段法線模式，待實際資料驗證後再決定是否加入混合模式 UI。

大型 IFC 若只需要 3D Tiles，可加 `--skip-standalone-glbs`。它會略過 `<name>_flat.glb`、`<name>_smooth.glb`、`<name>_smooth_full.glb` 與 `<name>_hybrid.glb` 的整體模型合併，避免額外記憶體峰值；所有 tileset、B3DM、metadata、IFC info 與 `clean_edges.glb` 仍會照常輸出。

一般 IFC -> 3D Tiles 轉檔完成後，程式會自動在 `out\<ifc-name>\` 產生一組 IFC info 檢查檔：

```text
ifc_info.html
ifc_info.json
ifc_products.csv
ifc_properties.csv
ifc_geometry_items.csv
```

若只想匯出 IFC 資訊、不產 GLB / tiles，可使用獨立指令：

```powershell
.\target\release\ifc_to_3dtiles.exe ifc-info `
  --input .\DJB-M-SU-_.ifc `
  --output .\out\DJB-M-SU-_info
```

`--input` 也可指定 IFC 目錄；此時每個 `.ifc` 會在 `--output\<ifc-name>\` 各自輸出一份 report。

`--source-epsg` 目前支援 `3825`、`3826`、`3827`、`3828`、`4326`、`3857`。其中 `4326` 以 x=longitude、y=latitude 解讀。

座標資訊在一般轉檔流程中最完整：`ifc_products.csv` 會包含每個已轉 product 的 WGS84 bbox / center；`ifc_info.html` 會顯示模型 WGS84 總範圍並用 Easymap CDN 小地圖定位 WGS84 extent。HTML report 採頁籤式表格，可在 Products / Properties / Geometry / Entities 間切換、搜尋目前頁籤，並用欄位開關控制表格欄位顯示。單獨跑 `ifc-info` 時不建立 mesh，座標欄位會留空。

## GLB to 3D Tiles

既有 `.glb` 可用 `glb-to-3dtiles` 轉成 b3dm tiles 與 `tileset.json`。這條路線不做 IFC 屬性解析、不產 BIM batch metadata，適合先把已整理好的 GLB 放進 Cesium demo。

GLB 轉檔會依 `--tile-target-bytes` 近似控制單顆 b3dm 大小，預設約 2.8MB。若遇到單一 indexed triangle primitive 過大，工具會在 primitive 內切 index range、重新 remap vertex、重建小 GLB，並重新計算每片 tile 的 POSITION bounds。這不是降面或壓縮畫質，而是把原本的大 geometry payload 分散成多顆 tile，讓 Cesium 串流載入更順。

貼圖處理：

- 來源 GLB 若使用內嵌 image bufferView，工具會把貼圖輸出一次到 `tiles/textures/`，各 tile GLB 以相對 URI 共用貼圖。
- 這可以避免每顆 b3dm 重複塞同一組貼圖，也是 `Terrain Remaked.glb` 從 74MB 單顆 b3dm 變成 2-3MB 多顆 b3dm 的關鍵。
- 來源 GLB 若原本使用外部 image URI，目前會保留該 URI；部署時需確認 texture 檔案相對於 tile URL 可被瀏覽器讀到。最穩的做法是先輸出成 embedded GLB，再交給本工具外掛化。

```powershell
.\target\release\ifc_to_3dtiles.exe glb-to-3dtiles `
  --input "..\Terrain Remaked.glb" `
  --output .\out `
  --longitude 120.644660 `
  --latitude 24.102594 `
  --height 0 `
  --tile-target-bytes 1500000 `
  --overwrite
```

`--longitude` / `--latitude` 是 WGS84 模型錨點；GLB 本身會保留原始局部座標，tileset root transform 負責把它放到地球上。

GLB 內容通常是 glTF Y-up；`glb_3dtiles_report.json` 會寫入 `source_up_axis` 與 `viewer_content_up_axis`。最新版 `out\html_template` 的 Three viewer 在 `contentUpAxis: "auto"` 時會讀這份 report；新版 `glb-to-3dtiles` 輸出預設標示為 viewer Z-up，不再額外旋轉。Three viewer 也會對 GLB material / primitive slice 主動載入 root children，避免房子外皮、路面、屋頂水塔或透明材質只載到一部分。

輸出內容：

```text
out\<glb-name>\
  tileset.json
  glb_3dtiles_report.json
  tiles\
    tile_0000.b3dm
    tile_0001.b3dm
    ...
    textures\
      image_0000.jpg
      image_0001.png
      ...
```

`glb_3dtiles_report.json` 會記錄 tile 數、目標大小、每顆 b3dm byte 數、geometry byte 估算、是否超過 target、座標軸提示，以及外掛化貼圖數量與總 bytes。

`Terrain Remaked.glb` 實測命令使用 `--tile-target-bytes 1500000` 時，輸出 28 顆 b3dm，最大約 1.41 MiB；67 張內嵌貼圖會集中到 `tiles/textures/`，總量約 40.6 MiB。Three viewer auto 模式可載入 28/28 個 material-slice tile，房子外皮、路面貼圖與屋頂水塔完整顯示。

## RVT Input

RVT 需要本機合法 Revit 2025-2027，並先建 Revit bridge：

```powershell
pwsh -NoProfile -ExecutionPolicy Bypass -File .\tools\build_revit_bridge.ps1 -Version 2026 -Configuration Release
```

轉檔：

```powershell
.\target\release\ifc_to_3dtiles.exe `
  --input ".\阻尼器(比例需調整).rvt" `
  --output .\out `
  --normal-mode both `
  --revit-version auto `
  --keep-ifc `
  --overwrite
```

細節見 [docs/rvt_revit_ifc.md](docs/rvt_revit_ifc.md)。

找不到 Revit 時，console 會提示官方安裝入口：

- Autodesk Account: <https://manage.autodesk.com/products>
- Revit Free Trial: <https://www.autodesk.com/products/revit/free-trial>

非預設安裝路徑可用 `--revit-exe "D:\...\Revit.exe" --revit-version 2026` 指定。若誤把 `C:\Program Files\Autodesk\Revit 2025` / `2026` / `2027` 這類安裝資料夾傳給 `--bridge-assembly`，工具也會自動把它當作 Revit 安裝提示使用；真正的 bridge DLL 仍會從 `target\revit_bridge\<version>\RvtToGlb.RevitIfcExporter.dll` 讀取。

## Demo Viewer

Demo viewer 在：

```text
out/DJB-M-SU-_/index.html
```

同層需有 Cesium：

```text
out/DJB-M-SU-_/Cesium-1.141/Build/Cesium/Cesium.js
```

建議用本機 HTTP server 開，不要直接用 `file://`：

```powershell
cd C:\Users\stw_s\Desktop\ifc_to_3dtiles\out\DJB-M-SU-_
python -m http.server 8098
```

開啟：

```text
http://127.0.0.1:8098/index.html
```

## Three.js Comparison Viewers

先準備本機 vendor，不把第三方大檔提交進 git：

```powershell
pwsh -NoProfile -ExecutionPolicy Bypass -File .\tools\prepare_three_vendor.ps1
```

開純 Three.js 版：

```text
http://127.0.0.1:8098/index_three.html
```

開 MapLibre + Three.js 版：

```text
http://127.0.0.1:8098/index_maplibre_three.html
```

這兩頁用來比較 renderer / 圖台整合效能，讀同一份 `tileset.json`、`tileset_smooth_90.json`、`tileset_smooth.json`。

## CAD Inspect Pipeline

Phase 1C 建立可信 inspect DB，不產生 3D Tiles：

```powershell
pwsh -NoProfile -ExecutionPolicy Bypass -File .\tools\run_phase1c_dxf_entity_inspect.ps1
```

主要輸出：

```text
out\inspect_tamkang\entity_inspect_report.json
out\inspect_tamkang\cad_entities\<source_id>.entities.jsonl
out\inspect_tamkang\project_inspect.db
```

Phase 1C 的 DWG 盤點沿用 `ODA -> ACAD2000 / DXF -> OGR entity-level inspect`。此流程中的 DGN 仍標記為 `needs_alternative_route`。[CAD 預覽與分磚](docs/cad-preview.md) 可直接讀取 DWG 或 V8 DGN，無需 ODA。使用 `cad-preview` 產生彩色 GLB，或用 `cad-tiles` 產生本機 3D Tiles 1.1、圖元報表與大型圖面分區入口。

Phase 1D 從 SQLite + manifest 匯出 QA 報表，先回答為什麼 source 被 quarantine：

```powershell
pwsh -NoProfile -ExecutionPolicy Bypass -File .\tools\export_inspect_review.ps1
```

輸出：

```text
out\inspect_tamkang\review_report.html
```

報表內容包含 8 個 source 狀態、selected scale、raw / P0.5-P99.5 bbox、warning、quarantine reason、duplicate score、entity count、layer / geometry type 統計。

Phase 1E 做第二層 quarantine drilldown 與 approval workflow：

```powershell
pwsh -NoProfile -ExecutionPolicy Bypass -File .\tools\run_phase1e_drilldown.ps1
```

主要輸出：

```text
out\inspect_tamkang\qa\duplicate_pairs.json
out\inspect_tamkang\qa\entity_outliers.json
out\inspect_tamkang\qa\approved_sources.json
out\inspect_tamkang\qa\rejected_sources.json
out\inspect_tamkang\qa\needs_review_sources.json
```

Phase 1E 會同步更新 `out\inspect_tamkang\review_report.html`，加入 duplicate compare、管理中心 outlier 與 approval manifest summary。

Phase 1F 建立 approved-only publish skeleton，不做 CAD -> 3D Tiles：

```powershell
pwsh -NoProfile -ExecutionPolicy Bypass -File .\tools\run_phase1f_publish_skeleton.ps1
pwsh -NoProfile -ExecutionPolicy Bypass -File .\tools\run_phase1f_viewer.ps1
```

主要輸出：

```text
out\inspect_tamkang\normalized\<source-id>\source_manifest.json
out\inspect_tamkang\publish\sources_manifest.json
out\inspect_tamkang\publish\debug_overlays.json
out\inspect_tamkang\publish\index.html
```

`publish\sources_manifest.json` 只包含 approved source；rejected / needs_review 只進 `debug_overlays.json` 給 QA viewer 畫 bbox。
`publish\index.html` 會內嵌這兩份 manifest，直接用 `file://` 開也不需要再 request JSON；Viewer 預設停用 Cesium ion 底圖，避免 QA skeleton 因外部底圖 request failed 中斷。
Phase 1F QA viewer 會套用 NLSC `EMAP5` WMTS 作地理參考底圖；若 WMTS 載入失敗，bbox overlay 仍可顯示。
若透過 IIS 看到 `401.3`，代表 IIS AppPool 沒有讀取 `publish` 目錄 ACL；Phase 1F QA viewer 建議直接用 `run_phase1f_viewer.ps1` 啟動 `http://127.0.0.1:8120/index.html`。

Phase 1G 在 Phase 1F publish skeleton 上加入 Spatial QA overlay，不做 geometry publish，也不做 layer isolate：

```text
out\inspect_tamkang\publish\spatial_qa_manifest.json
out\inspect_tamkang\publish\index.html
```

`spatial_qa_manifest.json` 是 browser-facing QA evidence；瀏覽器不直讀 SQLite。正式 runtime 仍只吃 `publish\sources_manifest.json` 的 approved source，rejected / needs_review / duplicate / outlier 只走 QA overlay。

Phase 1G viewer 支援：

- 點 bbox 顯示 source detail：approval、scale、bbox、warning、top layers、geometry types。
- AOI overlay：用 EPSG:3826 台灣工程 AOI 轉 WGS84 畫框。
- raw bbox / percentile bbox 切換：判讀 stray point 造成的 bbox 放大。
- duplicate compare overlay：顯示 `DJB-M-SU-監測.dwg` vs `主橋.dwg` 的重疊證據。
- outlier marker：顯示 `管理中心_全.dwg` 可疑 entity 位置，點 marker 看 FID、layer、score、reason。

Phase 1H 追加 QA navigation：

- 左側 source list / search，可依 source、status、warning、layer、geometry type 搜尋。
- source detail 顯示 `aoi_status`、`aoi_gap_m`、`bbox_inflation_ratio`。
- 點 source 直接 zoom 到 P0.5/P99.5 bbox；detail panel 可切 raw / percentile zoom。
- Duplicate / Outliers 快捷按鈕可直接打開 comparison / top outlier drilldown。

Phase 1H Runtime 建立第一條 approved-only geometry runtime skeleton，仍不是正式 CAD -> 3D Tiles：

```powershell
pwsh -NoProfile -ExecutionPolicy Bypass -File .\tools\run_phase1h_runtime_publish.ps1
```

主要輸出：

```text
out\inspect_tamkang\publish\runtime_manifest.json
out\inspect_tamkang\publish\runtime_budget_report.json
out\inspect_tamkang\publish\spatial_pick_index.json
out\inspect_tamkang\publish\runtime_metadata\dwg-12d5f1b6.json
out\inspect_tamkang\publish\runtime\dwg-12d5f1b6\runtime.glb
out\inspect_tamkang\publish\runtime\dwg-12d5f1b6\runtime_metadata.json
out\inspect_tamkang\publish\runtime\dwg-12d5f1b6\runtime_pick.json
```

規則：

- runtime 只讀 `qa\approved_sources.json`，目前只包含 `dwg-12d5f1b6 / 主橋塔.dwg`。
- rejected / needs_review 只留在 QA overlay，不會進 `runtime_manifest.json` 或 geometry。
- Phase 1H geometry 是 entity bbox proxy GLB，只用來驗證 approved gate、source-aware rendering、minimal metadata 與 Cesium loading。
- runtime metadata 只保留 `feature_id`、`source_id`、`explode_group_key`、`ifc_type`、`material_id`；完整 CAD/IFC 查詢仍回 inspect DB / QA manifests。
- `runtime_pick.json` 只存 bbox picking index，不是屬性資料 source of truth。
- `spatial_pick_index.json` 是 publish root 的 runtime-only pick index，先供後續 Cesium hybrid pick fallback 使用；它使用 local bbox，不修改 GLB、不塞 invisible mesh。

Phase 1K 建立 approved-only minimal geometry preview 與 bad geometry triage：

```powershell
pwsh -NoProfile -ExecutionPolicy Bypass -File .\tools\run_phase1k_geometry_preview.ps1
```

主要輸出：

```text
out\inspect_tamkang\publish\geometry_preview\raw.glb
out\inspect_tamkang\publish\geometry_preview\tile.glb
out\inspect_tamkang\publish\geometry_preview\tileset.json
out\inspect_tamkang\publish\geometry_preview\geometry_publish_report.json
out\inspect_tamkang\publish\geometry_preview\geometry_diagnostic_report.json
```

`geometry_diagnostic_report.json` 只做 bad geometry triage：比對 geometry bbox / pick bbox，標出 line 太細、bbox mismatch、outlier、face/transform 可疑，方便先判斷「爛在哪」，不修 geometry、不改 publish schema。

Phase 1L 會把同一份診斷報告同步寫到 `publish\geometry_diagnostic_report.json`，並補強欄位：

- `bboxOverlapRatio` / `mismatchLevel`
- `distanceFromSceneCenter` / `sizePercentile`
- `triangleDensity` / `abnormalAspectRatio`
- `severityScore` / `problemFlags`

QA viewer 可用 `bad geometry only`、`bbox mismatch`、`outlier geometry`、NaN、huge bbox、tiny bbox、degenerate、transform mismatch 等 filter 快速定位壞 feature。`runtime_qa_report.json` 也會統計 bad / mismatch / NaN / outlier geometry counts。

Phase 1M 會再輸出 `publish\geometry_transform_diff_report.json`，針對 bbox mismatch / transform mismatch / far away feature 做 detailed diff，包含 center delta、size ratio、diagonal ratio、overlap ratio、possibleCause histogram 與 farAwayFeatureIds。這階段仍只診斷，不修 tiny bbox、不改 viewer UI。

Phase 1N 會先清掉 minimal geometry preview 的退化噪音：tiny / zero-area / near-zero feature 會分類成 `skip`、`keep_as_point_marker`、`inflate_for_debug_only`、`keep_raw`。`geometry_publish_report.json` 會新增 `skipped_tiny_feature_count`、`debug_marker_count`、`degenerate_skipped_count`、`debug_inflated_feature_count`；`geometry_diagnostic_report.json` 每筆 feature 會新增 `cleanupAction` 與 `meshExported`，讓 debug inflation 不再被誤判為 transform mismatch。

Phase 2A 會改善 minimal geometry preview 的可視性，但仍維持單一 GLB。`geometry_publish_report.json` 會新增 `visual_category_counts`、`line_width_exaggeration`、`surface_shading_mode`、`double_side_debug_available`；viewer 會顯示 Visual Preview controls 與 triangles / lines / skipped / markers / category stats。可用下列指令產 screenshot baseline：

```powershell
pwsh -NoProfile -ExecutionPolicy Bypass -File .\tools\run_phase2a_preview_screenshot.ps1
```

輸出在 `out\inspect_tamkang\publish\screenshots\phase2a_preview.png` 與 `phase2a_visual_report.json`。第一版只做 baseline artifact，不做 pixel diff。

Phase 2B 會把 preview semantic classification 改成雙軌：

- `strictCategory` / `strictConfidence`：正式統計、未來 gate / QA report 使用，保守分類。
- `suggestedCategory` / `suggestedConfidence`：viewer coloring、semantic legend、人工判讀輔助使用。
- `matchedRuleId` / `inferenceReason`：保留規則來源，方便追查是哪一條 config 命中。

語意規則不寫死在 Rust 核心，改由 `config\semantic_rules.default.json` 載入；專案若需要覆寫，可建立本機 `config\semantic_rules.local.json`。local 檔已被 `.gitignore` 忽略，適合放個案 layer/source 規則。規則支援 `category`、`strict_keywords`、`suggested_keywords`、`layer_regex`、`source_regex`、`geometry_types`、`confidence` 與 `aspect_hint`。

`geometry_publish_report.json` 會新增 `strict_category_counts`、`suggested_category_counts`、`strict_semantic_coverage`、`suggested_semantic_coverage`、`strict_unknown_ratio`、`suggested_unknown_ratio`、`category_confidence_histogram`、`semanticRulesSource`、`semanticRulesVersion`。GLB 顏色使用 `suggestedCategory`，但不改 source approval gate、不改 transform / pick / diagnostics pipeline。

Phase 2B Guardrail 會在 `tools\verify_index_page.ps1` 內執行 `tools\check_semantic_guardrail.ps1`，掃描 `src/**/*.rs`，禁止 production Rust 出現個案 source/layer 關鍵字。個案語意只能放在 tests、docs 或本機 `config\semantic_rules.local.json`。

Phase 2C 採 hybrid geometry fidelity：高信心 surface / linework 且有 optional WKT cache 時才進 real geometry pilot；低信心、unknown、annotation、marker、退化或 bbox-only feature 仍走 proxy，優先維持 diagnostics 乾淨。preview publish 會輸出 `geometry_fidelity_report.json`，並在 `geometry_publish_report.json` 補 `proxyFeatureCount`、`realGeometryFeatureCount`、`proxyReasonCounts`、`realGeometryReasonCounts`、`normalFixedCount`、`doubleSidedSurfaceCount` 與 `materialCategoryCounts`。

Viewer 會提供 line width 與 material mode 切換，讀取對應的 preview variant：`category/source/plain` 與 `wide/thin`。`suggested_unknown_ratio` 需視為 default rules 的 suggested 分類結果，只作 preview coloring 與人工判讀輔助，不等同正式 BIM classification。

## Verification

```powershell
cargo test
pwsh -NoProfile -ExecutionPolicy Bypass -File .\tools\verify_index_page.ps1
```

## Current Limits

- 主要支援 IFC2X3 product geometry；RVT 需先經 Revit IFC exporter。
- 幾何以 `FacetedBrep` / `ShellBasedSurfaceModel` / `MappedRepresentation` 為主，並支援 Revit 常見的 `IFCEXTRUDEDAREASOLID + IFCCIRCLEPROFILEDEF` 圓形鋼索/管狀構件。
- 顏色支援 IFC surface style，沒有 PBR material / texture。
- 不做 Draco / meshopt 壓縮。
- Viewer 目前預期輸出可包含：
  - `tileset.json`
  - `tileset_smooth_90.json`（智慧平滑）
  - `tileset_smooth.json`（全域平滑診斷）
