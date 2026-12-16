# history.md

## 2026-08-14 混合法線輸出（GlobalId override）

- 新增可選 `--normal-overrides <JSON>`：converter 仍保持通用，只讀版本化的目前 IFC `global_id` 規則，預設 flat；唯一且啟用的 `full_smooth` 規則才套全平滑。
- 有命中時才產生 `<stem>_hybrid.glb`、`tiles_hybrid\`、`tileset_hybrid.json`；未提供規則檔或規則全數未命中時，既有 flat／90°／全平滑診斷輸出不變，也不產生 hybrid 檔案。
- 每次提供規則檔都輸出 `normal_override_match_report.json`；`matched`、`missing`、`ambiguous`、`disabled` 可供稽核。任何缺失或歧義都保持 flat，避免誤把構件平滑。
- 平滑以 tile-local feature batch 隔離；選中的物件不會與相鄰物件共享法線。設定範例為 `config\normal_overrides.example.json`。
- 由於目前實際交付與測試 fixture 都可能不是 22 字元標準 IFC GlobalId，設定驗證只要求非空白且唯一；比對仍採完整字串精確相等。
- 此期依使用者決策只做混合資料輸出，不修改 edge line 分支，也不變更 viewer 三段法線 UI；.NET Registry／MariaDB／排程 Runner 待案件資料與命名原則確認後再作。
- 實體 smoke：以 `D:\GD\5project\115淡江大橋\原始資料\DJB-M-SU-監測(輕量IFC)\DJB-M-SU-監測.ifc` 與 8 筆使用者指定 GlobalId 轉至 `out\hybrid-smoke-20260814\DJB-M-SU-監測`。報表為 matched=8、missing=0、ambiguous=0、disabled=0；251 個 hybrid tiles 中有 16 個 B3DM 與 flat 版本不同，證明確有套用選擇性平滑。
- `DJB-M-SU-_2026_08_14.ifc` 與上述輕量 IFC 的 SHA-256 相同。首次嘗試同時輸出四套法線時，在 `write_standalone_glbs` 將 18,120 個 feature 聚合為單一 mesh，`Mesh::append_with_batch` 需保留約 432 MB 連續記憶體而 OOM；這不是 IFC 內容或 GlobalId 規則問題。
- 新增 `--skip-standalone-glbs`（預設 false）供大型檔的純 3D Tiles 轉檔；只跳過四個 model-wide standalone GLB，保留 tileset、B3DM、metadata、IFC info 與 clean edge GLB。`DJB-M-SU-_2026_08_14.ifc` 已以此模式成功輸出至 `out\direct-run-20260814\DJB-M-SU-_2026_08_14`：4 個 tileset、各 251 B3DM、8/8 override matched、16 個 hybrid B3DM 與 flat 不同。

## 2026-08-14 研究接續：驗證工具可攜性缺口

- `cargo test` 目前全數通過（155 個單元／契約測試，另含 1 個 gated RVT integration test）。
- `tools/verify_index_page.ps1` 的預設 `ViewerDir` 與 `ProjectRoot` 仍硬編碼為舊的 `C:\Users\stw_s\Desktop\ifc_to_3dtiles`，直接依 README 的指令執行會在目前工作區找不到 `index.html`。
- 即使明確傳入目前的 `out\html_template` 與專案根目錄，檢查器仍要求已移除的 `buildBaseSelectionStyle` 字串；實際 viewer 以 `setFocusEnabled(false)`、`applySelectionStyle()` 與 `clearFocusDisplay()` 保留焦點 OFF 選取行為，故為 stale static contract，不是功能缺失。
- 此問題只影響驗證工具的預設路徑，不代表 IFC/RVT 轉檔失敗；後續修正應改用相對於 `$PSScriptRoot` 的專案根目錄，並保留參數覆寫。

## 2026-08-14 淡江大橋物件 library 分層原則

- IFC -> 3D Tiles converter 必須保持通用，不掃描或硬編碼淡江大橋、甲方交付路徑、DGN 檔名或構件名稱。
- 淡江大橋專案另設物件管理層，負責盤點多版本 IFC/DGN 交付、保留來源追溯、管理「阻泥器／鋼索」等構件行為 library，並在每次輸入 IFC 時解析為 converter 可消費的通用規則檔。
- converter 只負責套用已解析、可稽核的本次 IFC feature 規則並回報命中／未命中；project layer 再利用報表處理跨版本 GlobalId 漂移與人工確認。
- 已定案的設計規格見 `docs/superpowers/specs/2026-08-14-djb-object-registry-normal-library-design.md`：跨版本 library 主鍵採 `(model_asset, dgn_element)`，本次 IFC 則解析為 `global_id`；未命中或歧義一律維持 flat。
- 初期持久化採 `project_registry.sqlite` 為唯一操作來源，`normal_library.seed.json`／JSONL／CSV 僅作人工匯入與交換格式；多人共用、權限或併發需求形成後，再以驗證過的 ETL 搬遷至 MariaDB，converter JSON contract 不變。
- 正式架構確認為 .NET 10 管理網站 + MariaDB；Windows Task Scheduler 啟動 .NET Framework 4.8 Runner EXE 執行轉檔。網站以內網 job API 與 Runner 交換 claim／heartbeat／結果，MariaDB 僅由網站存取；長時間轉檔不可在 HTTP request 或 IIS app pool 中執行。
- 已依此邊界拆出三份可獨立驗收的實作計畫：通用混合法線 converter、.NET 10 + MariaDB Registry 網站、.NET Framework 4.8 排程 Runner；三者只以版本化 `resolved_normal_overrides.json` 與內網 job API 串接。

## 2026-06-02 clean edge GLB 預設確認

- 使用者確認 `clean_edges.glb` 仍要轉出並保留，作為 export-time clean edge buffer，是合理的 Phase A 做法。
- Viewer 預設改以 `cleanEdgeRenderer: "glb"` 載入 `clean_edges.glb`；JSON `cleanAll` 僅保留給小量資料 / debug fallback。
- 金門橋約 25k+ clean edge 若一次用 Cesium runtime JSON polyline 畫出會卡死，因此 JSON cleanAll 必須 guarded，避免預設路徑讓 Cesium 一次建立過多 polyline。
- 本決策不修改原始 GLB mesh / IFC 幾何，只調整 clean edge overlay 的預設載入策略與測試覆蓋。

## 2026-06-02 金門橋 RVT 材質貼圖調查

- 以 `CJ02-金門大橋_F03_20260602test.ifc` 與 `.rvt` 重新匯出測試，確認橋面 feature 的 metadata/material 已含 `瀝青，瀝青`、`預設新材料`。
- Revit 內材料外觀有 `test_road.png`；但 Revit IFC export 只把它輸出成產品屬性 `識別資料 / 影像 = test_road.png`，IFC entity 中沒有 `IFCIMAGETEXTURE`、`IFCSURFACESTYLEWITHTEXTURES`、`IFCTEXTURECOORDINATE`。
- 目前 GLB 也沒有 `images` / `textures` / `samplers`，所以不是 viewer 漏顯貼圖，而是 IFC -> GLB 階段沒有真正 texture + UV 可用。
- 後續若要展示路面貼圖，可考慮「屬性影像 fallback」：用 `影像=test_road.png` 找到材質圖片，對該 product 生成展示用 planar UV/材質；但需標示為 visual aid，不等同 IFC 原生貼圖還原。
- 使用者手動匯出的 `IFC4X3_ADD2` 版本仍沒有 texture/image/UV entity，且沒有 `test_road.png` / `影像` 屬性；轉檔後 `style_item_count=0`、6 個 feature 全部使用 fallback 顏色。這版比 bridge 匯出的 IFC2x3CV2 更不利於材質追蹤。
- 第二次手動匯出 IFC4X3 後重測：仍無 `.png` / `test_road` / texture entity，轉檔可正常完成並載入 viewer，但 GLB `images/textures/samplers` 仍為 0。

## 2026-05-19

### RVT -> IFC -> GLB

- 採用 Autodesk Revit IFC exporter 路線，不使用 `dosymep/RevitCoreConsole` 當主流程。
- 新增 Rust RVT orchestration：
  - 偵測 Revit 2025 / 2026 / 2027。
  - 支援 `--revit-version auto|2025|2026|2027`。
  - RVT input 會寫 job JSON、安裝 Revit `.addin` manifest、啟動 Revit bridge、等待 IFC，再呼叫既有 IFC -> GLB / 3D Tiles pipeline。
  - 支援 `--keep-ifc`、`--bridge-assembly`、`--rvt-timeout-minutes`。
- 新增 C# `revit_bridge` add-in scaffold：
  - 讀取 `RVT_TO_GLB_JOB`。
  - 使用公開 Revit API `Application.OpenDocumentFile` 與 `Document.Export(..., IFCExportOptions)`。
  - 預設 IFC2x3 Coordination View 2.0，開啟 common property sets、Revit property sets、base quantities、material psets。
- 新增 revit-ifc tooling：
  - `tools/fetch_revit_ifc.ps1` pin `IFC_v25.4.40` / `IFC_v26.4.1` / `IFC_v27.0.1.1`。
  - `tools/build_revit_ifc.ps1` 可在本機抓回 tag 後嘗試編譯。
  - `tools/build_revit_bridge.ps1` 依 Revit 版本建置 bridge DLL。
- 擴充 IFC -> GLB：
  - 不再只限 `IfcBuildingElementProxy`，改抓有 `IfcProductDefinitionShape` 的 IFC product。
  - 保留 Revit-like property sets、surface style color、mapped representation。
  - 輸出 `<name>_flat.glb`、`<name>_smooth.glb`、`metadata.json`、`unsupported_geometry_report.json`。
  - GLB node/mesh `extras` 內含 feature metadata，另保留 `metadata.json` 方便外部檢查。
- 新增 tests：
  - Revit 版本偵測。
  - RVT job JSON 序列化。
  - Revit-like IFC wall fixture 的 flat/smooth GLB 與 metadata。
  - RVT gated integration test：需設定 `RVT_TO_GLB_SAMPLE_RVT` 且本機有 Revit 才執行，否則跳過。
- 驗證：
  - `cargo test` 通過。
  - PowerShell tooling syntax check 通過。
  - 本機未偵測到 `C:\Program Files\Autodesk\Revit 2025/2026/2027\RevitAPI.dll`，因此尚未做實機 RVT export。
- 後續補強：
  - 找不到 Revit 時，console 會提示 Autodesk Account 與 Revit Free Trial 官方入口。
  - 新增 `--revit-exe`，支援 Revit 安裝在非預設路徑時手動指定。
  - Revit 偵測不再只認 `Revit 2027` 精準資料夾，會掃描 Autodesk 安裝根目錄底下含 `Revit` 與支援年份的資料夾，例如 `Revit 2027 Release`、`Autodesk Revit 2025`。
  - Revit 2027 bridge build 修正為 multi-target `net8.0-windows;net10.0-windows`，`tools/build_revit_bridge.ps1 -Version 2027 -Configuration Debug` 已成功產生 `target/debug/revit_bridge/RvtToGlb.RevitIfcExporter.dll`。
  - 實機 Revit 2027 export 回報 `ModificationOutsideTransactionException`，已將 `Document.Export(..., IFCExportOptions)` 包入 Revit `Transaction`，失敗時 rollback。
  - Revit 開著時會鎖住 `target/debug/revit_bridge` DLL；Rust 預設 bridge 搜尋已改為優先使用 `target/revit_bridge/<version>/RvtToGlb.RevitIfcExporter.dll`，避免開發時覆蓋被鎖住的 runtime DLL。
  - 發現舊的 `*.rvt-export-result.json` 會讓 Rust 新啟動 Revit 後立刻讀到上一輪錯誤；已在每次 RVT export 前刪除 stale result，並加 regression test。

### Three.js 比較 viewer

- 新增 `out/DJB-M-SU-_/index_three.html`。
  - 純 Three.js + `3d-tiles-renderer`。
  - 用地面 / 水面 / 格網替代底圖，排除圖台變因。
- 新增 `out/DJB-M-SU-_/index_maplibre_three.html`。
  - MapLibre GL JS + Three.js custom layer + `3d-tiles-renderer`。
  - 支援 EMAP5、Google 航照圖、Google 電子地圖、OSM。
- 新增 `out/DJB-M-SU-_/three_viewer_common.js` 共用互動邏輯。
  - 選取黃色高亮。
  - 焦點顯示。
  - 爆炸。
  - 8 向移出方向盤。
  - 量距 / 量面。
  - 法線切換：平面、90°、全平滑。
  - 自動畫質：操作中 50%，停止後 100%。
  - 效能面板：FPS、frame time、tile stats、triangle estimate、memory / bytes estimate。
- 新增 `tools/prepare_three_vendor.ps1`。
  - 固定 Three.js `0.183.0`。
  - 固定 `3d-tiles-renderer` `0.4.21`。
  - 固定 MapLibre GL JS `5.24.0`。
  - vendor 放在 viewer 同層 `vendor/`，不進 git。
- 擴充 `tools/verify_index_page.ps1`，同時檢查 Cesium viewer、Three viewer、MapLibre+Three viewer 與 vendor 準備腳本。

## 2026-05-18

### 專案建立

- 建立 Rust CLI `ifc_to_3dtiles`。
- 目標鎖定 AECOsim IFC2X3 / `IfcBuildingElementProxy` / `FacetedBrep` / `MappedRepresentation`。
- 建立 STEP indexing parser、geometry pipeline、B3DM/GLB writer、tileset writer、CRS transform。
- 預設 CRS 使用 EPSG:3826，轉 WGS84/ECEF，tileset root 使用 ENU-to-ECEF transform。

### IFC Metadata / Style

- Batch Table 保留物件級 metadata：
  - `batch_id`
  - `ifc_step_id`
  - `global_id`
  - `ifc_type`
  - `name`
  - `description`
  - `dgn_element`
  - `site`
  - `building`
  - `storey`
  - `group_names`
  - `style_id`
  - `color_rgba`
  - `psets_json`
- 解析 IFC style chain，缺色使用 fallback 並寫入 `conversion_report.json`。

### Tiling / Normal Modes

- 以 feature AABB 做 spatial grid tiling。
- 支援 `--tile-max-features` 與 `--tile-max-triangles`。
- 加入平面 / 平滑法線輸出：
  - `--normal-mode flat`
  - `--normal-mode smooth`
  - `--normal-mode both`
  - `--smooth-angle-deg`
- 針對 demo 產生過三套 tiles：
  - flat
  - smooth 90°
  - smooth 180° / 全平滑
- 舊版實測較合適的切 tile 目標約為單檔 5MB；後續金門大橋案例發現單一大型 feature 會形成 400MB b3dm，已改為更小預設與單一 feature triangle chunk 切分。

### Cesium Viewer

- 在 `out/DJB-M-SU-_/index.html` 建立 demo viewer。
- Cesium 改用同層相對路徑 `./Cesium-1.141/Build/Cesium/`。
- 加入工具列：
  - 選取
  - 焦點顯示
  - 透地
  - 量距
  - 量面
  - 底圖選擇
  - 法線切換
  - 畫質控制
  - 爆炸
  - 移出方向盤
- 底圖支援：
  - EMAP5
  - Google 航照圖
  - Google 電子地圖
  - OSM
- 操作手感調整成較接近 ArcGIS，降低亂飛感。

### Selection / Focus / Explode / Move-Out

- 焦點 OFF 時仍可選取物件、看 metadata、爆炸、移出。
- 焦點 ON 時：
  - 被點選物件維持實體顯示。
  - 其他物件變半透明線稿。
- 爆炸只作用在被選取物件。
- 移出只作用在被選取物件。
- 移出 UI 改成 8 向方向盤，中間 `0` 還原，預設西南。
- 切換法線模式時，已選取物件會保持移出 / 爆炸狀態。

### Performance

- 加入 `viewer.resolutionScale` 畫質滑桿。
- 加入 `自動` 勾選：
  - 圖台移動中暫時降到 50%。
  - 停止後回到 100%。

### Git 化

- 加入 `.gitignore`。
- 決定 source / tests / tools / docs / viewer shell 進 git。
- 忽略 IFC、`target/`、generated tiles、local Cesium package。

### Revit IFCFACEBASEDSURFACEMODEL

- 使用 Revit 2027 匯出的 `阻尼器(比例需調整).ifc` 已確認是 `IFC2X3`，Body representation 為 `IFCFACEBASEDSURFACEMODEL((#IFCCONNECTEDFACESET))`。
- 原本 IFC→GLB 只支援 `IFCFACETEDBREP`、`IFCSHELLBASEDSURFACEMODEL`、`IFCMAPPEDITEM`，因此 RVT→IFC 成功後仍回報「沒有可轉換的 IFC product 幾何」。
- 新增 `mesh_face_based_surface_model`，沿用既有 `mesh_shell` 展開 `IFCFACE` / `IFCPOLYLOOP` 並產生 triangles。
- `convert.rs` 新增 `IFCFACEBASEDSURFACEMODEL` match arm，套用既有 transform、顏色 fallback、missing-color 統計流程。
- 驗證：
  - `cargo test` 通過。
  - `cargo build` 通過。
  - 直接轉 `out/阻泥器/阻尼器(比例需調整).ifc` 到 `out/阻泥器_ifc_verify/阻尼器(比例需調整)` 成功，產出 flat/smooth GLB、metadata、tiles、unsupported report。

### Local Project Baseline Freeze

- 新增 Task 0：先做現場盤點 / Freeze Baseline，再開始 project ingest 實作。
- `git status --short --branch`：`main...origin/main`，原本只剩 `sample_files/` 未追蹤；已補 `.gitignore` 忽略 `sample_files/`、`*.dgn`、`*.dwg`、`*.dxf`。
- `git log --oneline -5` 最新為：
  - `f01bcb5 Add CAD inspect metadata priorities to ingest plan`
  - `678ae86 Clarify per-source tileset publish plan`
  - `536c0fa Plan local project ingest workflow`
  - `c923d19 擴充 rvt`
  - `986cb16 擴充 rvt`
- `cargo test`：目前 shell PATH 找不到 `cargo`，Task 1 前需先修 Rust toolchain / PATH。
- 新增 `tools/inspect_cad_sources.ps1`，用於盤點 CAD 工具與樣本檔案分布，不執行轉檔。
- CAD probe 結果：
  - `ogrinfo`: `C:\ms4w_MSSQL\GDAL\ogrinfo.exe`
  - `ogr2ogr`: `C:\ms4w_MSSQL\GDAL\ogr2ogr.exe`
  - `ODAFileConverter`: `C:\bin\ODAFileConverter\ODAFileConverter.exe`
  - ODA File Converter 版本：`20.12.0.0`，標記為 `too_old_for_2026_cad_delivery`
  - sample files：8 檔，CAD 7 檔
  - `.dwg`: 4 檔，149,951,738 bytes
  - `.dgn`: 3 檔，240,211,456 bytes
  - `.ifc`: 1 檔，117,439,099 bytes
- 架構分層確認：
  - Rust = 主控與可信 pipeline
  - 外部工具 = CAD/DGN/DWG 轉換
  - SQLiteDB = 屬性資料
  - Cesium/JS = 顯示與互動
- 產品方向確認為 Local Web Platform / BIM-GIS workstation：
  - 後端核心優先 Rust CLI / worker，後續可加 Axum local API。
  - 可銜接既有 3wa 風格 PHP Dashboard 讀 SQLite / manifest。
  - 前端優先 Bootstrap + jQuery + GoldenLayout + Tabulator + jsTree + Cesium。
  - Cesium 是正式 GIS/BIM viewer；Three.js 只作 GLB / small model debug viewer。
  - 第一版不做 Rust GUI、Qt Desktop、Electron 全包。

### ODA File Converter Side-By-Side Update

- 使用者已安裝新版 ODA File Converter：
  - `C:\Program Files\ODA\ODAFileConverter 27.1.0\ODAFileConverter.exe`
  - `ProductVersion`: `27.1.0.0`
- 舊版保留：
  - `C:\bin\ODAFileConverter\ODAFileConverter.exe`
  - `ProductVersion`: `20.12.0.0`
- `tools/inspect_cad_sources.ps1` 已改成掃描多個 ODA 版本：
  - `C:\bin\ODAFileConverter*`
  - `C:\Program Files\ODA\ODAFileConverter*`
  - `ODA_FILE_CONVERTER_EXE` 環境變數覆寫
- CAD probe 現在輸出：
  - `oda_file_converters`
  - `preferred_oda_file_converter`
  - 相容舊欄位 `tools.oda_file_converter`
- 驗證結果：
  - preferred ODA 指向 `27.1.0.0`
  - `27.1.0.0` 標記為 `acceptable_baseline`
  - `20.12.0.0` 仍列出並標記為 `too_old_for_2026_cad_delivery`

### Project Ingest Task 1-3

- 新增 local project workspace manifest：
  - `WorkspaceLayout`
  - `ProjectManifest`
  - `SourceRecord`
  - `SourceFormat`
  - `SourceStatus`
- 新增 source discovery inspect 基礎：
  - 掃描 `.ifc`、`.rvt`、`.dgn`、`.dwg`
  - 略過未知副檔名
  - 產生 ASCII stable source id
  - CLI 新增 `inspect --input --output --source-epsg`
- 新增 georef / scale classifier：
  - 支援 scale candidates：`1000.0 / 1.0 / 0.1 / 0.01 / 0.001`
  - 使用 centroid + percentile bounds 判斷 AOI
  - raw bbox 飛出 AOI 時記 warning，不直接否決有效 source
  - `SourceTransform` 固定 canonical space：`EPSG:3826 meters / local ENU / Z-up`
- 驗證：
  - `cargo test` 通過
  - `ifc_to_3dtiles inspect` 跑 `sample_files\淡江大橋移交模型` 成功
  - `source_manifest.json` 抓到 8 個 source：DGN 3、DWG 4、IFC 1

### CAD Metadata Inspect Dump

- 新增 CAD hierarchy dump schema：
  - `models`
  - `references`
  - `levels`
  - `cells`
  - `shared_cells`
  - `attachments`
  - `element_classes`
  - `materials`
  - `line_styles`
  - `warnings`
- `inspect` 現在會為 DGN/DWG source 產生 `cad_metadata/<source-id>.json`。
- 尚未做真實 ODA/GDAL hierarchy 解析前，先寫 empty buckets 並記 warning，確保 viewer / publish / debug 有固定資料入口。
- 修正 source id 碰撞：
  - 原本中文檔名如 `主橋.dwg`、`主橋塔.dwg` 會壓成相同 ASCII slug。
  - 現在 source id 使用 ASCII slug + deterministic path hash。
- `inspect` 重跑時會清掉舊 `cad_metadata/*.json`，避免 stale sidecar 汙染報告。
- 驗證：
  - `source_manifest.json` source id 8/8 唯一。
  - CAD source 7 個，sidecar 7 個。

### Quarantine / Duplicate Core

- 新增 source status decision 核心：
  - centroid + percentile bounds 判斷 scale / AOI。
  - Z range 小於 5cm 時標記為 2D 並 quarantine。
  - 所有 scale candidates 都不在 AOI 時 quarantine。
- 新增 geometry fingerprint duplicate scoring：
  - vertex count
  - triangle count
  - bbox
  - surface area
- 這階段先提供可測核心，不直接套到 DGN/DWG inspect manifest；原因是 DGN/DWG 尚未有可信 geometry bbox / triangle / vertex 統計。

### CAD Probe Summary Integration

- Rust `inspect` 模組新增可解析 `cad_probe_report.json` 的 schema。
- 支援欄位：
  - `tools.ogrinfo`
  - `tools.ogr2ogr`
  - `tools.oda_file_converter`
  - `oda_file_converters`
  - `preferred_oda_file_converter`
  - `extension_distribution`
  - `cad_files`
- 驗證目前 probe report：
  - preferred ODA 為 `27.1.0.0`
  - 舊 ODA `20.12.0.0` 仍可列入 fallback
  - sample files 分布維持 `.dwg` 4、`.dgn` 3、`.ifc` 1
- 直接測試 `ogrinfo` 樣本：
  - DGN 樣本目前 GDAL 無法開啟。
  - DWG 樣本回報 libopencad 只支援 DWG R2000，無法支援目前 DWG 版本。
  - 因此短期 DGN/DWG hierarchy 不能依賴 GDAL/OGR，仍需 ODA conversion/probe route。

### Phase 1A Inspect Foundation Completed

- 今日成果定義為 `Phase 1A: Inspect foundation completed`。
- 已證實 OGR 不能當這批 DGN/DWG 的主路線：
  - DGN 樣本無法由目前 GDAL 開啟。
  - DWG 樣本版本超出 libopencad 支援範圍。
- 下一階段方向不再卡 OGR 原始檔 inspect，改走：
  - ODA 27.1.0 baseline
  - ODA conversion smoke
  - DGN/DWG 轉出 normalized CAD
  - 轉完再做 bbox / scale / fingerprint / hierarchy inspect
- 明日計畫已寫入：
  - `docs/superpowers/plans/2026-05-20-phase-1b-oda-conversion-smoke.md`

### Phase 1B Plan補充

- 在 ODA conversion smoke 前新增 `Task 0: Source Manifest Usability Fields`：
  - `display_name`
  - `original_file_name`
  - `relative_path`
- 針對 `DJB-M-SU-監測.dgn.i.dgn` 這類重複 CAD-like 副檔名新增 warning：
  - `possible_intermediate_or_export_copy`
- ODA conversion report 也要帶出：
  - `source_display_name`
  - `source_original_file_name`
  - `source_relative_path`

### Phase 1B ODA Conversion Smoke

- 已實作並執行 `tools/convert_cad_with_oda.ps1`。
- 本次全量 smoke：
  - attempted：7
  - success：4
  - failed：3
  - ODA version：`27.1.0.0`
  - target：`ACAD2018 / DWG`
- 結果判讀：
  - 4 筆 `.dwg` 可由 ODA 轉出 normalized DWG。
  - 3 筆 `.dgn` 皆失敗，ODA `.err` 顯示 `Invalid group code`，代表不能把這批 DGN 直接丟 ODA File Converter 當 DWG 類檔處理。
  - `*.dgn.i.dgn` 已帶出 `possible_intermediate_or_export_copy` warning，後續 duplicate / overlap 判斷要特別看。

### Phase 1B Normalized CAD Re-Inspect

- 已新增 `tools/inspect_normalized_cad.ps1`。
- `ACAD2018 / DWG`：
  - ODA 可轉出 4 筆 DWG。
  - 目前 GDAL/libopencad 仍無法 inspect，錯誤顯示只支援 `DWG R2000 [ACAD1015]`。
- `ACAD2000 / DWG`：
  - 檔頭確認為 `AC1015`。
  - GDAL/libopencad 仍失敗，錯誤為 `HEADERVARS section CRC doesn't match`。
- 單筆 `ACAD2000 / DXF` 探針：
  - `DJB-M-SU-監測.dwg` 可轉出 DXF 並被 OGR inspect。
  - OGR 可取得 layer extent，但 raw bbox 很大且 scale candidate 為空。
  - 下一步應走 `ODA -> DXF -> entity-level/percentile bbox`，不能只信 DXF layer extent。

### Phase 1C DXF Entity-Level Inspect

- 已新增 Rust `cad_entity_inspect` core：
  - 解析 OGR `ogrinfo -geom=YES` 的 WKT geometry。
  - 支援 `POLYHEDRALSURFACE Z` 座標掃描。
  - 產生 entity bbox、source raw bbox、P0.5/P99.5 percentile bbox、scale classifier、fingerprint。
- 已新增 `tools/run_phase1c_dxf_entity_inspect.ps1`：
  - source inspect
  - CAD probe
  - DWG only `ODA -> ACAD2000 / DXF`
  - layer-level evidence report
  - entity-level inspect + SQLite
- 本次實測：
  - DWG -> DXF：4/4 成功。
  - entity count：52,530。
  - parsed entity count：52,530。
  - skipped entity count：0。
  - `project_inspect.db` tables：`sources` 8、`entities` 52,530、`entity_bboxes` 52,530、`source_stats` 4、`fingerprints` 4、`conversion_runs` 4。
  - 3 筆 DGN 已回填 `needs_alternative_route`，原因是 `ODA invalid group code`。
- 初步分類：
  - `主橋塔.dwg`：`approved`，`selected_scale = 1.0`。
  - `DJB-M-SU-監測.dwg`、`主橋.dwg`、`管理中心_全.dwg`：`quarantined`，因 percentile bbox 仍超出 EPSG:3826 AOI，需下一步做 entity/layer outlier analysis。

### Phase 1D Inspect Review Dashboard / QA Report

- 新增 Rust `inspect_review` core：
  - 從 `project_inspect.db` + `source_manifest.json` 產生 review model。
  - 匯出 self-contained `review_report.html`，不吃 CDN，不碰 3D Tiles。
  - source list 顯示 8 個 source 的 status、selected scale、entity count、P0.5/P99.5 bbox、warning count、duplicate summary。
  - source detail 顯示 raw bbox、percentile bbox、z range、quarantine reason、warnings、top layers、geometry types。
- 新增 duplicate QA scoring：
  - 使用 percentile bbox、entity count、vertex count、layer histogram overlap。
  - 分數大於 0.8 時列入 duplicate candidates，供 publish 前人工確認。
- 新增 quarantine reason 判讀：
  - scale classifier 無法選出 allowed scale。
  - P0.5/P99.5 bbox 超出 AOI。
  - raw bbox 與 percentile bbox 差距過大，疑似 stray point / construction line。
  - z range 明確標示「不是 2D」或「可能是 2D」。
  - DGN 固定標示 `needs_alternative_route / ODA invalid group code`。
- 新增 `tools/export_inspect_review.ps1` 一鍵匯出：
  - 預設輸入 `out\inspect_tamkang`
  - 預設輸出 `out\inspect_tamkang\review_report.html`

### Phase 1E Quarantine Drilldown + Approval Workflow

- 新增 Rust `inspect_drilldown` core：
  - 直接讀 `project_inspect.db` + `source_manifest.json`。
  - 不重跑 ODA / OGR，不轉 3D Tiles。
  - 產生第二層 QA artifacts 到 `out\inspect_tamkang\qa`。
- Duplicate pair compare：
  - 比較 `DJB-M-SU-監測.dwg` / `主橋.dwg` 的 bbox、entity count、vertex count、layer histogram、geometry type histogram、fingerprint。
  - 目前建議保留 `DJB-M-SU-監測.dwg`，`主橋.dwg` 先列 rejected duplicate candidate。
- 管理中心 outlier drilldown：
  - 針對 `管理中心_全.dwg` 產出 `entity_outliers.json`。
  - 列出最遠 entity、最大 bbox entity、最大 Z range entity、outside AOI entity 與 layer outlier summary。
- Approval manifests：
  - `approved_sources.json`
  - `rejected_sources.json`
  - `needs_review_sources.json`
  - 第一版是機器建議 + 人工可修正，後續 publish pipeline 再把這三份當正式 gate。
- `review_report.html` 現在會加入 Phase 1E QA summary。

### Phase 1F Approved Source Publish Skeleton

- 新增 Rust `publish_skeleton` core：
  - 只讀 `qa/approved_sources.json` 作正式 publish runtime source。
  - `qa/rejected_sources.json` 與 `qa/needs_review_sources.json` 只輸出到 debug overlay。
  - 不做 CAD -> 3D Tiles，也不複製大型 DXF。
- 新增 CLI：
  - `ifc_to_3dtiles publish-approved --input out\inspect_tamkang --output out\inspect_tamkang\publish`
- 新增 `tools/run_phase1f_publish_skeleton.ps1`。
- 輸出：
  - `normalized/<source-id>/source_manifest.json`
  - `publish/sources_manifest.json`
  - `publish/debug_overlays.json`
  - `publish/index.html`
- 目前 approved runtime source 只包含：
  - `dwg-12d5f1b6 / 主橋塔.dwg`
- `review_report.html` 會追加 Phase 1F publish skeleton summary。
- 修正 `publish/index.html` 在 `file://` 直接開啟時的 QA viewer 問題：
  - 內嵌 `sources_manifest.json` / `debug_overlays.json`，避免 file mode request JSON 失敗。
  - 停用 Cesium 預設 ion/network 底圖，避免 skeleton viewer 因外部 request failed 觸發 render loop error。
- 新增 `tools/run_phase1f_viewer.ps1`：
  - 用 Python 本機 server 開 `publish/index.html`。
  - 避免 IIS / ASP.NET 因 AppPool ACL 造成 `401.3`。
- Phase 1F QA viewer 加入 NLSC `EMAP5` WMTS 作地理參考底圖，讓 bbox overlay 可直接對台灣地圖位置。

### Phase 1G Spatial QA Interaction

- 新增 Rust `spatial_qa` core：
  - 產生 browser-facing `publish/spatial_qa_manifest.json`。
  - 來源是 `source_manifest.json`、`project_inspect.db`、Phase 1E QA manifests、duplicate pairs 與 outlier report。
  - browser 不直讀 SQLite，正式 runtime 仍只吃 approved `sources_manifest.json`。
- Phase 1G-A：
  - `spatial_qa_manifest.json` 現在保留 approved / debug source 分流、AOI、duplicate compare、outlier marker、bbox、warnings、top layers、geometry type stats。
  - rejected / needs_review / duplicate / outlier 全部只走 Spatial QA overlay，不會進正式 publish runtime。
- Phase 1G-B：
  - `publish/index.html` 加入右側 source detail panel。
  - 支援點 bbox 顯示 approval reason、selected scale、raw / percentile bbox、warnings、top layers、geometry types。
  - 支援 AOI overlay、raw bbox / percentile bbox 切換、duplicate compare overlay、outlier marker。
  - 點 outlier marker 可看到 FID、layer、handle、geometry type、score、reason、bbox。
- 目前 QA manifest 統計：
  - approved runtime source：1
  - debug source：7
  - duplicate pair：1
  - outlier marker：40
- 本階段仍不做 geometry publish，也不做 layer isolate。

### Phase 1H Spatial QA Navigation

- 在 `spatial_qa_manifest.json` 的 source detail 補：
  - `aoi_status`
  - `aoi_gap_m`
  - `bbox_inflation_ratio`
- `aoi_gap_m` 以 EPSG:3826 meter 表示 W/S/E/N 四方向超出 AOI 的距離，方便快速判斷 quarantine 是否為飛點 / scale / origin 問題。
- `bbox_inflation_ratio` 用 raw bbox 面積除以 percentile bbox 面積，快速看 raw bbox 是否被 stray geometry 放大。
- `publish/index.html` 補左側 `Source QA` navigation：
  - source list
  - search
  - source click zoom
  - duplicate drilldown
  - top outlier list
- 右側 detail panel 現在能直接 zoom raw / percentile bbox。
- 本階段仍不做 geometry publish，也不做 layer isolate；正式 runtime gate 仍只吃 approved。

### Phase 1H Approved Geometry Runtime Skeleton

- 新增第一條 approved-only runtime geometry skeleton：
  - CLI：`ifc_to_3dtiles runtime-publish --input out\inspect_tamkang --output out\inspect_tamkang\publish`
  - wrapper：`tools/run_phase1h_runtime_publish.ps1`
- Runtime 只讀 `qa/approved_sources.json`：
  - 目前 runtime source 只包含 `dwg-12d5f1b6 / 主橋塔.dwg`
  - rejected / needs_review 不會進 `runtime_manifest.json`、`runtime_budget_report.json` 或 runtime geometry。
- 新增 Rust modules：
  - `runtime_publish.rs`
  - `runtime_metadata.rs`
  - `runtime_geometry.rs`
- 輸出：
  - `publish/runtime_manifest.json`
  - `publish/runtime_budget_report.json`
  - `publish/runtime_metadata/<source-id>.json`
  - `publish/runtime/<source-id>/runtime.glb`
  - `publish/runtime/<source-id>/runtime_metadata.json`
  - `publish/runtime/<source-id>/runtime_pick.json`
- Geometry 採 Phase 1H 指定的 `Entity BBox Proxy`：
  - 每個 approved entity bbox 產生一個 proxy box。
  - 退化 bbox 會補 0.25m 最小厚度。
  - GLB 使用 source percentile bbox center 當 local origin，並在 `runtime_manifest.json` 寫入 `model_matrix`、`origin_epsg3826`、`origin_wgs84`。
  - GLB 寫 `_BATCHID`，batch order 對應 `runtime_metadata.features`。
- Runtime metadata 嚴格保持輕量：
  - `feature_id`
  - `source_id`
  - `explode_group_key`
  - `ifc_type`
  - `material_id`
  - 禁止 `psets_json`、CAD hierarchy、raw property dump、大型文字欄位。
- `runtime_pick.json` 只作 Cesium picking index，不是完整屬性 source of truth。
- `publish/index.html` 新增 `approved geometry` toggle：
  - 讀 `runtime_manifest.json`
  - 載 `runtime.glb`
  - 讀 `runtime_pick.json` 建透明 pick boxes
  - 點 runtime feature 顯示 minimal metadata
  - bbox / AOI / duplicate / outlier QA overlays 繼續可用。

### Phase 1G-C Runtime Pick Index Backend

- 新增 backend-only `publish/spatial_pick_index.json`：
  - `version`
  - `crs`
  - `sources`
  - `features`
  - `warnings`
- 每個 feature 保留 runtime pick fallback 需要的輕量欄位：
  - `featureId`
  - `sourceId`
  - `layer`
  - `name`
  - `category`
  - `bbox`
  - `center`
  - `radius`
  - `metadataRef`
- `spatial_pick_index.json` 使用 `local` bbox，搭配每個 source 的 `origin_epsg3826`、`origin_wgs84`、`model_matrix`，為後續 Cesium ray-vs-bbox fallback 做準備。
- 若 feature 缺 bbox，會寫入 `warnings` 並跳過該 feature，不中斷 publish。
- `runtime_budget_report.json` 補：
  - `pick_index_generated`
  - `pick_index_feature_count`
  - `pick_index_warnings`
- 本階段不改 viewer click 行為、不改 GLB geometry、不塞 invisible mesh。

### Phase 1J Source QA Decision Workflow

- `publish/index.html` 新增 runtime-only source QA decision workflow：
  - `Approve`
  - `Reject`
  - `Needs Review`
  - `Alternative Route`
  - reviewer note
  - browser download `source_qa_decisions.json`
- 決策結果不回寫 `qa/approved_sources.json`、`publish/sources_manifest.json` 或 geometry publish gate。
- `tools/verify_index_page.ps1` 的 `runtime_qa_report.json` 補決策統計：
  - `approvedCount`
  - `rejectedCount`
  - `needsReviewCount`
  - `alternativeRouteCount`
- DGN / alternative route source 在 viewer 預設歸為 `Alternative Route`，避免和一般人工複查混在一起。

### Phase 1K Minimal Geometry Preview

- 新增 approved-only 最小幾何 preview pipeline：
  - CLI：`ifc_to_3dtiles geometry-preview --input out\inspect_tamkang --output out\inspect_tamkang\publish`
  - wrapper：`tools/run_phase1k_geometry_preview.ps1`
- 新增 Rust `geometry_preview` core：
  - 只讀 `qa/approved_sources.json` 進入 preview。
  - 使用 `project_inspect.db` 的 entity bbox / geometry type。
  - `LINESTRING` / polyline 類型產生細 bbox prism。
  - `POLYGON` / `POLYHEDRALSURFACE` / face 類型產生簡化 bbox volume mesh。
  - 不做材質 fidelity、不做 LOD、不做壓縮、不塞完整 BIM/CAD metadata。
- 輸出：
  - `publish/geometry_preview/raw.glb`
  - `publish/geometry_preview/tile.glb`
  - `publish/geometry_preview/tileset.json`
  - `publish/geometry_preview/geometry_publish_report.json`
- 本次 approved source `dwg-12d5f1b6 / 主橋塔.dwg` preview 統計：
  - feature：1,314
  - line feature：35
  - surface feature：1,279
  - triangle：15,768
  - raw/tile GLB：約 1.9MB
- `publish/index.html` 新增預設開啟的 `minimal geometry preview` toggle：
  - 載入 `geometry_preview/raw.glb`
  - QA bbox / AOI / rejected / needs review / duplicate / outlier overlay 繼續可開關。
  - `spatial_pick_index.json` 與 hybrid pick flow 不變。

### Phase 1K-Fix Bad Geometry Triage

- 新增 bad geometry diagnostic report，不急著修模型，先分類幾何問題來源：
  - 座標 / transform 可疑
  - face / degenerate triangle
  - line / polyline 太細或零厚度
  - source outlier
  - geometry bbox 與 pick bbox mismatch
- `geometry-preview` 會同步輸出：
  - `publish/geometry_preview/geometry_diagnostic_report.json`
- 每個 published preview feature 記錄：
  - `vertexCount`
  - `triangleCount`
  - `bbox`
  - `pickBBox`
  - `center`
  - `size`
  - `hasNaN`
  - `hasDegenerateTriangles`
  - `normalStatus`
  - `transformStatus`
  - `bboxCenterDistance`
  - `bboxSizeRatio`
  - `problemCategory`
- `publish/index.html` 新增診斷 overlay：
  - `bad geometry only`
  - `bbox mismatch`
  - `outlier geometry`
- 本階段只做驗屍與可視化，不修改正式 publish schema、不修 geometry、不改 spatial pick schema。

### Phase 1L Geometry Diagnostics

- 將 1K-Fix 擴成正式 geometry diagnostics pipeline，root publish 也會輸出：
  - `publish/geometry_diagnostic_report.json`
  - 舊路徑 `publish/geometry_preview/geometry_diagnostic_report.json` 保留相容。
- 每個 feature 診斷欄位補強：
  - `diagonalLength`
  - `hasInfinite`
  - `degenerateTriangleCount`
  - `zeroAreaTriangleCount`
  - `duplicateVertexRatio`
  - `bboxOverlapRatio`
  - `mismatchLevel`
  - `distanceFromSceneCenter`
  - `sizePercentile`
  - `triangleDensity`
  - `abnormalAspectRatio`
  - `severityScore`
  - `problemFlags`
- Viewer diagnostics overlay 補：
  - severity heat color
  - geometry bbox vs pick bbox compare：geometry bbox 依 severity 上色，pick bbox 用 cyan。
  - filters：NaN、huge bbox、tiny bbox、degenerate、transform mismatch。
- `runtime_qa_report.json` 補 geometry diagnostics summary：
  - `badGeometryCount`
  - `bboxMismatchCount`
  - `NaNGeometryCount`
  - `outlierGeometryCount`
- 本階段仍只定位問題，不修 geometry、不改 publish schema。

### Phase 1M Geometry Transform Diagnosis

- 新增 transform diff report，先診斷、不修 geometry：
  - `publish/geometry_transform_diff_report.json`
- 只納入 Phase 1L 標出的 bbox mismatch / transform mismatch / far away feature。
- 每筆 diff 保留：
  - `geometryBBox`
  - `pickBBox`
  - `geometryCenter`
  - `pickCenter`
  - `centerDelta`
  - `centerDistance`
  - `geometrySize`
  - `pickSize`
  - `sizeRatioXYZ`
  - `diagonalRatio`
  - `overlapRatio`
  - `possibleCause`
- `possibleCause` 目前分類：
  - `local_world_offset`
  - `axis_swap`
  - `sign_flip`
  - `scale_mismatch`
  - `z_offset`
  - `source_offset_missing`
  - `tiny_bbox_noise`
  - `unknown`
- far away feature 會額外輸出：
  - `distanceFromSceneCenter`
  - `nearestNormalFeatureDistance`
  - `sourceOffsetCandidate`
- `runtime_qa_report.json` 補：
  - `transformDiffFeatureCount`
  - `possibleCauseHistogram`
  - `farAwayFeatureIds`
- 本階段不修 tiny bbox、不改 viewer UI。

### Phase 1N Degenerate Geometry Cleanup

- minimal geometry preview 對 tiny / zero-area / near-zero feature 加入 cleanup classification：
  - `skip`
  - `keep_as_point_marker`
  - `inflate_for_debug_only`
  - `keep_raw`
- preview publish safety：
  - 過短 line / layer `0` noise 不輸出 mesh。
  - tiny surface 但仍有 layer metadata 者，改輸出 debug marker。
  - 長線但 bbox 近零者，只做 debug-only inflation，不再當作 transform mismatch。
- `geometry_publish_report.json` 補：
  - `skipped_tiny_feature_count`
  - `debug_marker_count`
  - `degenerate_skipped_count`
  - `debug_inflated_feature_count`
- `geometry_diagnostic_report.json` 每個 feature 補：
  - `cleanupAction`
  - `meshExported`
- Phase 1N 的重點是降低 preview 診斷噪音；正式 schema、spatial pick schema、viewer UI 皆不改。

### Phase 2A Visual Geometry Quality

- 採用 C 版：Visual + QA baseline。
- minimal geometry preview 仍維持單一 GLB，不先拆 surfaces / lines / markers 多包。
- Rust preview 端新增 rule-based visual category：
  - `wall`
  - `slab`
  - `beam`
  - `column`
  - `annotation`
  - `linework`
  - `marker`
  - `unknown`
- `geometry_publish_report.json` 補：
  - `visual_category_counts`
  - `line_width_exaggeration`
  - `surface_shading_mode`
  - `double_side_debug_available`
- viewer 新增 Visual Preview 控制與 stats：
  - surfaces / lines / markers
  - QA bbox
  - pick overlay
  - double-side debug
  - triangle / line / skipped / marker / inflated / category histogram
- 新增 screenshot baseline 工具：
  - `tools/run_phase2a_preview_screenshot.ps1`
  - `tools/phase2a_preview_screenshot.mjs`
  - 輸出 `publish/screenshots/phase2a_preview.png`
  - 輸出 `publish/screenshots/phase2a_visual_report.json`
- 本階段先產可重跑的視覺基準，不做 pixel diff，不修正式 CAD geometry。

### Phase 2B Semantic Geometry Classification

- 目標：降低 approved preview 的 suggested unknown ratio，讓 preview 開始具備基本 BIM/CAD semantic。
- 採用 dual-track classification：
  - `strictCategory` / `strictConfidence`：正式統計、後續 gate / QA report 使用。
  - `suggestedCategory` / `suggestedConfidence`：viewer coloring、semantic legend、人工判讀輔助使用。
  - `matchedRuleId` / `inferenceReason`：保留命中的 config 規則與分類來源。
- 語意規則改為外部 config：
  - 預設規則：`config/semantic_rules.default.json`
  - 個案覆寫：`config/semantic_rules.local.json`
  - `.gitignore` 忽略 local 規則，避免把個案 layer/source 規則寫回核心。
  - 規則支援 category、strict / suggested keywords、layer / source regex、geometry type condition、confidence、bbox aspect hint。
- 分類類別固定：
  - `wall`
  - `slab`
  - `beam`
  - `column`
  - `pipe`
  - `annotation`
  - `terrain`
  - `linework`
  - `marker`
  - `unknown`
- `geometry_publish_report.json` 補：
  - `strict_category_counts`
  - `suggested_category_counts`
  - `strict_semantic_coverage`
  - `suggested_semantic_coverage`
  - `strict_unknown_ratio`
  - `suggested_unknown_ratio`
  - `category_confidence_histogram`
  - `semanticRulesSource`
  - `semanticRulesVersion`
- viewer 補 semantic legend / category filter / strict-vs-suggested mode；GLB 顏色使用 `suggestedCategory`。
- 本階段不改 source approval gate、不改 geometry transform、不改 spatial pick / diagnostics schema。

### Phase 2B Guardrail

- 新增 `tools/check_semantic_guardrail.ps1`。
- `tools/verify_index_page.ps1` 會先執行 guardrail。
- guardrail 掃描 `src/**/*.rs`，禁止 production Rust 出現個案 source/layer 關鍵字。
- 個案語意允許留在 tests、docs、或本機 `config/semantic_rules.local.json`。
- 移除 production 既有個案詞：
  - duplicate recommendation 改為 generic entity-count 策略。
  - QA outlier drilldown 改為挑選 raw bbox diagonal 最大的 source。
  - runtime group 顏色改成 hash-based，不看特定 layer 名稱。

### Phase 2C Hybrid Geometry Fidelity

- preview publish 新增 hybrid geometry decision：
  - high-confidence surface / linework 且 optional WKT cache 可用時，才走 real geometry pilot。
  - unknown、annotation、marker、低信心、退化、bbox-only 或 WKT parse fail 一律 fallback proxy。
- CAD entity inspect schema 先預留 `entity_geometry` WKT cache；現有 DB 沒有 WKT 時不阻塞 publish。
- proxy 視覺升級：
  - line proxy 加厚度，長線分段避免過細閃爍。
  - marker 改成更清楚的 debug cube / axis arms。
  - tiny / zero-area feature 不硬三角化，保持 diagnostics clean。
- real geometry pilot：
  - surface 做簡單 triangulation、degenerate triangle skip、normal recompute。
  - linework 走厚線 prism。
  - real geometry 只在不破壞 bbox / diagnostics 時使用。
- 新增 fidelity outputs：
  - `publish/geometry_fidelity_report.json`
  - `publish/geometry_preview/geometry_fidelity_report.json`
  - `category/source/plain` x `wide/thin` preview variants。
- `geometry_publish_report.json` 補：
  - `proxyFeatureCount`
  - `realGeometryFeatureCount`
  - `proxyReasonCounts`
  - `realGeometryReasonCounts`
  - `skippedDegenerateCount`
  - `normalFixedCount`
  - `doubleSidedSurfaceCount`
  - `materialCategoryCounts`
  - `semanticClassificationNote`
- viewer 新增 fidelity stats、line width toggle、material mode toggle；QA bbox、pick overlay、diagnostics overlay 維持原流程。
- `suggested_unknown_ratio` 已標註為 default rules 的 suggested 分類結果，只作 preview 輔助，不代表正式 BIM classification。

### RVT Bridge Install Dir Auto Hint

- 使用者執行 `--bridge-assembly "C:\Program Files\Autodesk\Revit 2027"` 時，原本會被當成 bridge DLL 路徑而失敗。
- `--bridge-assembly` 現在若收到含 `Revit.exe` 的 Revit 安裝資料夾，會自動把它當成 Revit install hint 使用，支援 2025 / 2026 / 2027。
- bridge DLL 仍使用本工具預設位置 `target\revit_bridge\<version>\RvtToGlb.RevitIfcExporter.dll`，或可直接傳 DLL / 含 DLL 的資料夾。
- 本機已用 Revit 2027 release bridge 實測 RVT -> IFC -> GLB 成功。
- 目前 checkout 曾缺 `tileset_smooth_90.json` alias；已補回 converter 與 regression test。

### B3DM Tile Size Control

- 金門大橋輸出發現 `tile_0054.b3dm` 約 400MB；根因是 tiler 只在 feature 之間切，單一 IFC product 超過 triangle budget 時仍整包塞進一顆 b3dm。
- 新增單一大 feature triangle chunk 切分：同一 feature 會保留原始 triangles，只分散到多顆 b3dm，不做 decimation、不降畫質。
- 預設 tiling 從 `tile_max_features=500` / `tile_max_triangles=200000` 改為 `50` / `20000`，目標讓一般 b3dm 約落在 2-3MB 級距。
- 新增 regression test：單一 12 triangle feature 在 `tile_max_triangles=4` 時會拆成 3 顆 b3dm，smooth tile 同步拆分。
- 已用金門大橋 IFC 重轉驗證：`tiles` / `tiles_smooth` / `tiles_smooth_90` 各 435 顆 b3dm，最大單檔約 2.41MB、平均約 2.22MB。

### IFC SweptSolid Cable Recovery

- 使用者指出 `CJ02-金門大橋_F03_20260521.ifc` 轉出後鋼索不見。
- 調查結果：鋼索存在於 IFC，product 為 `#6603771 IFCBUILDINGELEMENTPROXY`，名稱 `P44橋柱預力鋼纜:P44橋柱預力鋼纜:531572`。
- 幾何路徑是 `MappedRepresentation -> SweptSolid -> IFCEXTRUDEDAREASOLID`，profile 為 `IFCCIRCLEPROFILEDEF`，不是 `IfcCableSegment` / `IfcTendon` / `IfcSweptDiskSolid`。
- 根因：converter 原本只支援 Brep / FaceBasedSurfaceModel / ShellBasedSurfaceModel / MappedItem，沒有把 `IFCEXTRUDEDAREASOLID + IFCCIRCLEPROFILEDEF` 建成 mesh；空 mesh skipped product 又未被寫入 unsupported report。
- 已新增圓形 profile extrusion meshing，預設用 24 segment 轉成封閉圓柱，不做減面。
- 已補 regression tests：
  - `swept_solid_circle_proxy_converts_to_glb_with_metadata`
  - `unsupported_report_includes_skipped_empty_products`
- 實測重轉 `CJ02-金門大橋_F03_20260521.ifc`：converted features 從 87 增為 88，metadata 已包含 `P44橋柱預力鋼纜`；tile 最大約 2.41MB。
- 剩餘未支援項目目前會正確列在 `unsupported_geometry_report.json`：`IFCEXTRUDEDAREASOLID` 65 個多為 arbitrary profile with voids，`IFCGEOMETRICCURVESET` 2 個。

### HTML Template Basemap Selector

- 使用者要求 `out/html_template` 範本加入常用底圖選擇：EMAP5、Google 街景圖、Google 航照圖、OSM。
- `index.html` Cesium 版已有底圖 selector 與 provider；本次統一顯示文字與排序。
- `index_maplibre_three.html` / `index_three.html` 補可見「底圖」標籤，選項統一為 `EMAP5`、`Google 街景圖`、`Google 航照圖`、`OSM`。
- `three_viewer_common.js` 的 MapLibre raster basemap label 同步改為 `Google 街景圖`；value 維持 `googleRoadmap` 以避免破壞既有狀態相容性。
- 使用者已確認 template 內有出現底圖選擇器。

### IFC Info Export

- 使用者希望能匯出 IFC info，提供 HTML / CSV 檢查細節。
- 新增 `ifc-info` CLI 子指令，可只讀 IFC 並輸出：
  - `ifc_info.html`
  - `ifc_info.json`
  - `ifc_products.csv`
  - `ifc_properties.csv`
  - `ifc_geometry_items.csv`
- 一般 IFC -> 3D Tiles 轉檔也會自動在 `out\<ifc-name>\` 產生同一組 IFC info，不需要額外再跑一次。
- report 目前涵蓋 product 清單、property set / single value、shape representation item、resolved geometry type、supported flag、converted flag、triangle count，以及 top entity type 統計。
- security scan 發現 CSV 匯出若直接給 Excel 開啟，來源 IFC 字串可形成 formula injection；CSV writer 已對 `=`、`+`、`-`、`@` 開頭的 cell 加前置 apostrophe 防護，HTML / JSON 維持原值。
- 使用者補充希望座標資訊也要看得到；一般轉檔產生的 IFC info 曾補 EPSG:3826 與 WGS84，後續依使用者要求簡化為只輸出 WGS84：
  - report-level：模型 WGS84 bbox、center、georef origin。
  - product-level：每個 converted product 的 WGS84 bbox / center。
  - HTML report 用 Easymap CDN `https://www.focusit.com.tw/easymap/easymap/easymap.js` 建小地圖，以 WGS84 extent 定位模型範圍，座標分量改為逐行顯示避免 x/y/z 黏在一起。
  - `--source-epsg` 轉 WGS84 擴充支援 `3825`、`3826`、`3827`、`3828`、`4326`、`3857`；金門大橋 IFC 可用 `--source-epsg 3825`。
- 使用者希望 IFC info 更方便看屬性資料；`ifc_info.html` 改為頁籤式表格：
  - `Overview`：統計卡、WGS84 座標、小地圖。
  - `Products` / `Properties` / `Geometry` / `Entities`：各自獨立表格。
  - 搜尋框只篩目前頁籤，`Products` 的 property count 可直接切到 `Properties` 並用 StepId 篩選。
  - 每個頁籤會依目前表格產生欄位開關，方便隱藏不需要看的欄位。

### Cesium PBR / Metal Material Test

- 使用者提供測試目標：`out\CJ02-金門大橋_F03_20260522high\index.html`。
- 使用者希望改善客戶覺得材質太素的問題，先試金屬材質方向。
- 已閱讀 Cesium 2024-10-31 PBR / Khronos PBR Neutral tone mapping 分享；重點是新版 glTF PBR、反射與 tone mapping 會讓模型更亮、更接近 glTF 生態系顯示結果。
- 目前該 viewer 使用 Cesium 1.141，`viewer.scene.highDynamicRange = false`，尚未加入材質 / tone mapper UI。
- 本次輸出 `conversion_report.json` 顯示 `style_item_count = 0`，88 個 converted features 都使用 fallback 顏色，適合先在 viewer 端用 `CustomShader` 做可切換金屬感實驗，不先改 IFC/GLB 轉檔資料。
- 使用者架設 `http://localhost/CJ02` 後遇到 500；IIS log 顯示 `500 19 5`，根因是 IIS app pool / anonymous identity 沒有讀取 Desktop 輸出資料夾與 `web.config` 的權限。
- 已對 `out\CJ02-金門大橋_F03_20260522high` 補 `IIS_IUSRS` 與 `IUSR` read/execute 權限；`/CJ02/`、`index.html`、`tileset.json`、`.b3dm` 皆回 200。
- 後續瀏覽器發現 `Cesium is not defined`，根因是 `/CJ02/` 下的 `../Cesium-1.141` 會解析成站台根目錄 `/Cesium-1.141`，IIS 未掛出該共用資料夾。
- 因新增 IIS virtual directory 需要全域 IIS 設定寫入權限且被拒，改用輸出資料夾內修法：`index.html` 的 Cesium 路徑改為 `./Cesium-1.141/...`，並在該資料夾建立 `Cesium-1.141` junction 指向 `out\Cesium-1.141`。
- 已用瀏覽器 fresh URL 驗證 `/CJ02/?v=20260522-0531` 顯示 Cesium toolbar 且 status 為 `Loaded: tileset.json`。
- 使用者確認要試金屬材質後，已在 `out\CJ02-金門大橋_F03_20260522high\index.html` 加入 viewer 端材質切換：
  - `原始`
  - `銀灰金屬`
  - `深色金屬`
  - `高反光測試`
- 金屬模式使用 Cesium `CustomShader` + `LightingModel.PBR`，調整 diffuse/specular/roughness/emissive，不改原始 tiles / GLB。
- viewer 已啟用 HDR，並將 post process tonemapper 設為 `Cesium.Tonemapper.PBR_NEUTRAL`，搭配 directional light 讓金屬反光更明顯。
- 驗證結果：`index.html` 仍無 UTF-8 BOM；`/CJ02/`、Cesium.js、`tileset.json`、第一顆 `.b3dm` 皆 HTTP 200；瀏覽器 fresh tab 可載入 canvas，材質下拉切到 `銀灰金屬` 後狀態顯示 `材質：銀灰金屬（PBR 金屬）`，無 Cesium 錯誤面板。
- 使用者後續要求大氣層、太陽光、水波、陰影與時間控制都要用開關 / bar：
  - 新增 `大氣`、`太陽`、`陰影`、`水波` 四個 checkbox，預設皆開啟。
  - 新增 `時間` range bar，範圍 `00:00` 到 `23:59`，預設用瀏覽器目前時間，也可用 query `time=HH:MM` 指定。
  - `太陽` 會切換 Cesium sun 顯示與 `SunLight`，`陰影` 會同步 `viewer.shadows`、globe shadow receive mode、tileset shadow mode。
  - `水波` 使用 Cesium `Material.WaterType` + `waterNormals.jpg` 在 tileset bounding sphere 下方建立一片 viewer 端海面 primitive，並用 requestRender timer 讓水波動畫更新。
- 除錯記錄：一開始把 `skyAtmosphere` 設為 boolean `true`，Cesium 1.141 內部會把它當物件呼叫 `setDynamicLighting`，造成 `TypeError: s.setDynamicLighting is not a function`。已改為 `skyAtmosphere: undefined` 讓 Cesium 建立預設 `SkyAtmosphere`，並用 `skyBox: undefined` 讓 sun 物件存在；月亮維持隱藏。
- 驗證結果：marker check 通過、`index.html` 仍無 UTF-8 BOM、`/CJ02/` 與 `waterNormals.jpg` HTTP 200；瀏覽器 reload 後無 Cesium 錯誤面板，四個開關預設 ON，時間 bar 可調整到 `12:00`，畫面可看到明顯陰影。
- 使用者覺得高反光金屬有「黃金聖戰士」感；本輪先未調材質色調，避免和 UI 排列變更混在一起比較。
- 使用者要求 `大氣`、`太陽` 移到 `陰影` 那排前面；已在 visual tools 裡加強制 row break，讓第二排順序固定為 `大氣`、`太陽`、`陰影`、`水波`、`時間`。
- 驗證結果：layout marker 通過、`index.html` 仍無 UTF-8 BOM、`/CJ02/` HTTP 200；瀏覽器量測控制項 top/left 確認 `大氣`、`太陽`、`陰影`、`水波`、`時間` 同排且順序正確，無 Cesium 錯誤面板。
- 使用者詢問是否可知道模型由哪些項目組成，並在右側列出項目，讓使用者決定哪些零件套高反光材質。
- 調查結果：
  - `metadata.json` 有 88 個 converted feature，可用 `name`、`ifc_step_id`、`ifc_type` 建清單。
  - feature 分組後約 31 組，其中包含 `P44橋柱預力鋼纜`、多個 `金門大橋-橋墩_TYPE *`、以及第一到第十六單元橋台節塊。
  - 3D Tiles feature property 已可用 `ifc_step_id` 條件精準指定零件。
- 已新增右側 `項目列表` panel：
  - 從 `metadata.json` 載入並依 `name` 去掉最後 tag 分組。
  - 提供搜尋、`全選目前`、`清除高反光`。
  - 每組 checkbox 勾選後會把該組所有 `ifc_step_id` 加入局部高反光集合。
- 已擴充材質 `CustomShader`：
  - 沒有勾選項目時維持原本整體材質邏輯。
  - 有勾選項目時，shader 會用 `fsInput.metadata.ifc_step_id` 判斷命中的 feature，只對命中項目使用 `高反光測試` 參數。
  - 當左側材質為 `原始` 時也能只讓勾選項目高反光，方便比較。
- 驗證結果：marker check 通過、`index.html` 仍無 UTF-8 BOM、`/CJ02/`、`metadata.json`、`tileset.json` HTTP 200；瀏覽器載入後項目清單顯示 `31 組 / 88 件`，搜尋 `鋼纜` 只剩 `P44橋柱預力鋼纜`，勾選後狀態顯示 `局部高反光：1 組`，無 Cesium 錯誤面板。
- 使用者要求調整 CJ02 viewer 工具列版面：
  - `底圖` 選項從第二排移到第一排尾端，接在量測工具後面。
  - `時間` slider 從工具列移到整個圖台底部中央，保留 `00:00` 到 `23:59` 控制與瀏覽器目前時間預設。
  - `太陽` 與 `大氣` 位置交換，第二排環境開關順序改為 `太陽`、`大氣`、`陰影`、`水波`。
- 驗證結果：`index.html` 仍無 UTF-8 BOM、`/CJ02/?v=layout-bottomtime-20260522` HTTP 200；瀏覽器 DOM 量測確認底圖在第一排量測工具後方、時間 dock 位於 viewport 底部中央、`太陽` 在 `大氣` 前方，且無 Cesium 錯誤面板。
- 使用者把 IIS root 改到 `ifc_to_3dtiles\out`，測試 URL 改為 `http://localhost/CJ02/CJ02-金門大橋_F03_20260522high/`；`index.html` 的 Cesium asset 路徑已改回上一層 `../Cesium-1.141/...`，水波 normal map 同步改為上一層。
- 使用者要求 `透地` 預設開啟；已把按鈕預設改為 `透地 ON`，app state 預設 `undergroundEnabled: true`，並在 viewer 初始化後套用 `globe.depthTestAgainstTerrain = false`。
- 右側 `項目列表` 每組右側新增 `定位` 按鈕：
  - 讀取 `ifc_info.json` 的 converted product `wgs84_center` / bounds，以 `ifc_step_id` 對回 metadata 項目分組。
  - 點定位會飛到該組中心，狀態列顯示 `定位：<名稱> · lon, lat`，並在 Cesium 中加青色 point + label 作為位置提示。
  - 無定位資料時按鈕會 disabled，但目前 CJ02 的 31 組都有可用定位資料。
- 驗證結果：需求檢查紅綠流程通過；inline scripts parse 通過；`index.html` 仍無 UTF-8 BOM；`http://localhost/CJ02/CJ02-金門大橋_F03_20260522high/`、`/CJ02/Cesium-1.141/Build/Cesium/Cesium.js`、`ifc_info.json` 皆 HTTP 200。瀏覽器實測新 URL 載入後 `透地 ON`、項目清單 `31 組 / 88 件`、31 個定位按鈕可用，點第一個 `第一單元_橋台節塊` 後狀態顯示 `定位：第一單元_橋台節塊 · 118.263211, 24.444712`，列表出現 1 個 located row，無 Cesium 錯誤面板。
- 使用者要求點模型時，右邊 `項目列表` 也要捲到該筆並 focus；已新增模型選取到列表的聯動：
  - `handleFeatureSelection` 取得 picked feature 後，讀取 `ifc_step_id`，用右側 group 的 `stepIds` 對回項目組。
  - 對回後設定 `focusedGroupKey`，必要時清空搜尋條件讓該筆可見，重新 render 後 `scrollIntoView({ block: "center" })`，並把 DOM focus 放到該 row。
  - 右側 row 會加 `.model-focused` outline；點空白或切換模式清除模型選取時，列表焦點框也會同步清掉。
- 驗證結果：需求檢查紅綠流程通過；inline scripts parse 通過；`index.html` 仍無 UTF-8 BOM；`http://localhost/CJ02/CJ02-金門大橋_F03_20260522high/?v=model-focus-static-20260522` HTTP 200。瀏覽器實測先定位到 `第一單元_橋台節塊`，再點模型附近後，右側同名 row 變成 `.model-focused`，DOM focus 在該 row，無 Cesium 錯誤面板。
- 使用者發現右側 `項目列表` 與 Cesium 屬性細節 InfoBox 會互相遮蓋；已調整 CSS：
  - 桌面版 `.cesium-infoBox` 固定保留右側項目列表寬度，停在項目列表左邊。
  - 窄視窗下 InfoBox 改到上方區塊，右側項目列表維持底部區域，避免互蓋。
- 使用者詢問夜晚時光線是否能整個暗下來；已新增時間 bar 驅動的夜間暗化：
  - 新增 `nightDimmer` overlay，只蓋 Cesium 圖台，不蓋工具列或右側 panel。
  - `getNightFactor()` 以時間計算夜晚/黎明/白天/黃昏係數，午夜最大、白天為 0。
  - `applyTimeOfDay()` 會同步更新 dimmer opacity，並讓 Cesium light intensity 依夜晚係數下降。
- 驗證結果：需求檢查紅綠流程通過；inline scripts parse 通過；`index.html` 仍無 UTF-8 BOM；`http://localhost/CJ02/CJ02-金門大橋_F03_20260522high/?v=night-static-20260522` HTTP 200。瀏覽器實測 `time=00:00` 時 dimmer opacity 為 `0.580`，白天時間 dimmer opacity 為 `0.000`；選到模型後 InfoBox 右邊界 `1092`、項目列表左邊界 `1104`，無重疊且無 Cesium 錯誤面板。
- 使用者詢問右側 `項目列表` 為什麼點擊後會自己偷捲；根因是 checkbox、定位、全選目前、清除高反光與清除模型選取都會呼叫 `renderItemGroups()`，而該函式用 `replaceChildren()` 重建列表時沒有保留 `itemList.scrollTop`。
- 已把 `renderItemGroups(options)` 加入 `preserveScroll` 選項；清單自身互動改用 `renderItemGroups({ preserveScroll: true })`，點模型後對應右側 row 的 `scrollIntoView()` 行為則維持不變。
- 驗證結果：紅燈檢查先確認缺少 `preserveScroll` 後，修正後全部通過；inline scripts parse 通過；`index.html` 仍無 UTF-8 BOM；`http://localhost/CJ02/CJ02-金門大橋_F03_20260522high/?v=item-scroll-static-20260522` HTTP 200。瀏覽器實測把項目清單捲到 `scrollTop=620` 後，點可見 `定位` 與 checkbox，兩次 `scrollTop` delta 都是 `0`，目前頁面無新增錯誤。
- 使用者回報右側項目個別勾選高亮材質看起來沒有成功；根因是舊式 b3dm batch table 的 `ifc_step_id` 可被 InfoBox / `Cesium3DTileStyle` 讀到，但不能可靠作為 `CustomShader` fragment metadata 欄位。只改用 `featureIds.featureId_0` 也不行，因為每個 tile 的 batch id 都從 0 重新開始，會誤亮其他 tile。
- 已把個別高亮改為 overlay tileset 架構：
  - 主 tileset 用 `Cesium3DTileStyle` 依勾選的 `ifc_step_id` 隱藏被高亮項目。
  - 第二份 `highlightTileset` 只顯示被勾選項目，並套用 `高反光測試` CustomShader，達成個別項目高亮材質。
  - 原本點模型選取用的 selected overlay 保持獨立；base style 現在會同時合併模型選取與項目高亮條件。
  - 移除局部高亮 shader 對 `fsInput.metadata.ifc_step_id` 的依賴，避免 GPU metadata 不存在時靜默失效。
- 驗證結果：紅燈檢查先確認缺 overlay / style condition / metadata 依賴問題後，修正後全部通過；inline scripts parse 通過；`index.html` 仍無 UTF-8 BOM。瀏覽器實測 `material=original` 與 `material=mirror` 兩種 URL 下，勾選第一筆後 `data-highlight-overlay=ready`，狀態列顯示 `局部高反光：1 組（高亮材質）`，且無 highlight / CustomShader / metadata console 錯誤。

### 2026-05-27 BIM 智慧平滑與曲面感知 tessellation

- 使用者指出 BIM 模型不適合全域 smooth shading；正式視覺應採「曲面平滑、結構保稜、曲面感知 tessellation」。
- 已新增曲面感知 smoothing：
  - 同 batch / 同 feature 內依頂點位置群組，不跨物件平滑。
  - 使用面積 + 角點權重產生連續曲面法線。
  - 90 度頂面/側面、牆角、樓板邊界等硬邊不再被正式 smoothing 吃掉。
- 圓形擠出由固定 24 段改為依半徑與視覺誤差選擇 24 / 48 / 64 段，避免小構件過肥、大構件太粗。
- 轉檔輸出語意調整：
  - `<name>_smooth.glb` 與 `tileset_smooth_90.json` / `tiles_smooth_90\` 為正式智慧平滑。
  - `<name>_smooth_full.glb` 與 `tileset_smooth.json` / `tiles_smooth\` 為全域 full smooth 診斷，不建議當 BIM 正式視覺。
  - `conversion_report.json` 新增 `full_smooth_tile_count`。
- 已補 TDD regression：
  - 曲面感知 smoothing 會保留 cap/side 硬邊。
  - 連續弧面相鄰面會平滑成一致法線。
  - 圓形擠出 segments 隨半徑提高但最多 64。
  - `tiles_smooth_90` 與 `tiles_smooth` 不再是同一份 b3dm。

### 2026-05-27 GLB 單檔包成 3D Tiles

- 使用者詢問能否利用 `ifc_to_3dtiles` 將既有 GLB 轉成 3D Tiles，並提供 `C:\Users\johnho\Desktop\rvt_to_glb\Terrain Remaked.glb`。
- 已檢查該 GLB：version 2、約 75MB、POSITION accessor 範圍約數百公尺，屬局部模型座標。
- 使用者提供 demo 錨點 `120.644660,24.102594`；此點先作為 WGS84 root transform anchor，高度預設 0m。
- 新增 `glb-to-3dtiles` 子命令：
  - 讀取 GLB JSON chunk 的 POSITION accessor `min` / `max` 建立 bounding volume。
  - 將原 GLB 包成單顆 `tiles/tile_0000.b3dm`。
  - 輸出 `tileset.json` 與 `glb_3dtiles_report.json`。
  - 此路線不解析 IFC 屬性、不拆 mesh、不產 BIM batch metadata，定位由 `--longitude` / `--latitude` / `--height` 控制。
- 已在 `run.bat` 加入 `Terrain Remaked.glb` 的測試命令。

### 2026-05-27 GLB 分磚與貼圖外掛化

- 使用者回報 `Terrain Remaked.glb` 轉出單顆 `tile_0000.b3dm` 約 74MB，要求切碎到單顆約 2-3MB。
- 已檢查來源 `procedural-city-5.zip`：GLB 內有 67 張內嵌 texture image bufferView，zip 內另有 texture pack；目前實際使用的 `Terrain Remaked.glb` 已是貼圖內嵌版本。
- `glb-to-3dtiles` 改為：
  - 內嵌 image bufferView 輸出一次到 `tiles/textures/`，tile GLB 以相對 URI 共用貼圖，避免每顆 b3dm 重複包整組貼圖。
  - 依 `--tile-target-bytes` 切 mesh primitive。
  - 若單一 indexed triangle primitive 本身過大，會切 index range、重建小範圍 vertex/accessor/bufferView，並重新計算 POSITION bounds。
  - 保留 root `extensionsUsed` / `extensionsRequired`，避免材質 extension 在切片後遺失宣告。
- `run.bat` 的 `Terrain Remaked.glb` demo 改用 `--tile-target-bytes 2500000`。
- 實測輸出 `out\Terrain Remaked`：16 顆 b3dm，最大約 2.34 MiB，67 張貼圖外掛化共約 42.6MB。
- README 已補充 GLB 分磚章節：說明 tile target 語意、indexed primitive 內部分片、內嵌貼圖外掛化、外部貼圖 URI 注意事項、輸出目錄結構、report 欄位與 `Terrain Remaked.glb` 實測結果。

### 2026-05-29 HTML template 共用設定

- 使用者確認之後會自行把 `out\html_template` 複製到新輸出資料夾測試；本次只專注修改該範本資料夾。
- 新增 `out\html_template\config.js` 作為 `index.html`、`index_three.html`、`index_maplibre_three.html` 的共用預設設定來源。
- 共用設定涵蓋底圖、法線模式、畫質、自動畫質、焦點、爆炸、移出方向、地面顯示；Three / MapLibre Three 另支援 `contentUpAxis` 與 `doubleSided`。
- `contentUpAxis: "auto"` 會以 `glb_3dtiles_report.json` 判斷 GLB-derived tiles 是否需要額外軸向修正；新版 GLB output 由 report 標示為 viewer Z-up，legacy 無 report 時才 fallback 到 Y-up。IFC/RVT tiles 預設維持 Z-up。遇到特殊模型可在 `config.js` 或 URL query 強制 `y` / `z`。
- Three 系列 viewer 的 module import 改成同資料夾 `./three_viewer_common.js`，讓 `html_template` 複製進單一輸出資料夾後可以自包含 viewer common 檔。

### 2026-05-29 GLB 外皮消失修正

- 使用者回報 `Terrain Remaked.glb` 轉成 3D Tiles 後，`index_three.html` 可看到地面與部分物件，但房子外皮沒有完整出現。
- 根因不是來源 GLB 缺資料，而是 GLB 分磚是 material / primitive slice，不是空間 tile；若 Three 3D Tiles renderer 只依目前視角載入部分 child tile，外牆、地面、透明材質等 slice 會被拆散顯示。
- `glb-to-3dtiles` 調整：
  - root transform 維持標準 ENU -> ECEF，符合 3D Tiles 對 glTF Y-up content 的處理方式。
  - `glb_3dtiles_report.json` 新增 `source_up_axis: "gltf-y-up"` 與 `viewer_content_up_axis: "z"`；Three 3D Tiles renderer 已處理 glTF content orientation，新版 template auto 模式不再額外旋轉 GLB output。
  - GLB child tile bounding volume 改共用 root bounds，避免 material slice 被當成獨立空間 tile 裁掉。
  - GLB bounds 會套用 node transform，避免 source GLB 節點位移後 bounding volume 不準。
- `out\html_template\three_viewer_common.js` 調整：
  - GLB-derived tiles 會套用 DoubleSide，降低背面裁切造成的牆面消失。
  - GLB-derived material-slice tiles 會主動 queue root children，並提高 3D Tiles renderer cache 設定，避免只載入部分材質 slice。
  - Three viewer 點選效果改為只顯示黃色 bounding border，不再用黃色半透明 mesh 填滿整個物件，避免選取焦點過度刺眼。
- 使用者後續發現部分角度整個模型消失；根因是 Three 3D Tiles renderer 在貼近或進入模型 bounding volume 的視角會把 GLB material-slice children 判為 `visible/active = 0`，但資料其實仍在 cache。
  - 已新增 GLB visibility guard：記錄已載入的 GLB tile scene，renderer update 後把 material-slice scene 保持可見，並把 mesh `frustumCulled` 關閉。
  - performance panel 若 renderer stats 與 guard 狀態不同，會以 guarded label 顯示，方便判讀這類非空間分磚的視角保護。
- 實測 `Terrain Remaked.glb` 暫存輸出：`--tile-target-bytes 1500000` 產生 28 顆 b3dm；Three viewer auto / z 模式顯示 `double side on`、`visible/loaded/active tiles 28/28/28`，房子外皮、路面貼圖與 `rooftop_tank` 所在的 `tile_0027.b3dm` 都完整出現。
- 使用者回報黃色選取框仍不對，期望可標到建物本身；根因是 GLB output 每顆 b3dm 只有單一 batch metadata，無法像 IFC 一樣直接以 BIM feature 選取。
  - Three viewer 對 GLB-derived tiles 改用命中三角形的 connected component 產生選取框，避免框到整個 material slice / tile。
  - 針對屋頂這類水平 component，選取框會自動向下延伸到地面並略放大 footprint，使 demo 可呈現「建物本身」的黃色外框；IFC/RVT 有 batch metadata 的正式 BIM 選取邏輯不受影響。
- 使用者回報 Cesium `index.html` 拉近瀏覽時模型會被地圖/水面遮掉。
  - 根因同樣與 GLB material-slice tiles 及近距離 depth test 有關；`透地 OFF` 時相機貼近或穿入地面/水面範圍，Cesium 的 terrain depth 會把模型內容擋掉。
  - Cesium template 改為偵測 `glb_3dtiles_report.json`：GLB-derived tiles 預設 `underground: auto`，並開啟近距離 depth guard。
  - GLB Cesium tileset 載入時使用較保守設定：`maximumScreenSpaceError = 0`、關閉 moving request culling / children bounds culling、提高 cache，避免非空間分磚在拉近時被裁切或卸載。

### 2026-05-29 Cesium 版亮色背景與模型打光

- 使用者回報主管覺得 `index.html` 的光澤亮度比 `index_three.html` 差，懷疑是 Cesium 版黑色宇宙背景造成觀感偏暗。
- `out\html_template\index.html` 改為亮色 Cesium visual preset：
  - CSS / `scene.backgroundColor` / `globe.baseColor` 預設改成與 Three viewer 接近的淡藍 `#bfdde7`。
  - 新增 `DirectionalLight`，預設 `lightIntensity: 4.2`，避免無天空盒時模型只吃到偏暗的預設光。
  - 對 tileset 套用 `imageBasedLightingFactor` 與 `lightColor` boost，讓 GLB 來源的建物貼圖在 Cesium 裡不要比 Three 版本悶太多。
- `out\html_template\config.js` 新增 Cesium 可調參數：`backgroundColor`、`globeBaseColor`、`lightIntensity`、`imageBasedLighting`、`modelLightBoost`；也支援 URL query 覆蓋，方便現場微調展示亮度。
- 使用者覺得簡化版 `index.html` 太陽春，要求改回 `out\CJ02-金門大橋_F03_20260522high\index.html` 的完整 viewer 版本當 template 基底。
  - `out\html_template\index.html` 已改用高版 Cesium viewer：保留右側項目列表、材質模式、太陽 / 大氣 / 陰影 / 水波、時間列、局部高反光與定位功能。
  - 同步移植本輪新增的 `config.js` 載入、亮色背景 / globe base、模型光照 boost、GLB close-view depth guard、GLB tileset 保守載入設定。
  - `config.js` 的 Cesium 區塊新增 `materialMode`、`atmosphere`、`sun`、`shadow`、`water`、`time`，讓高版 viewer 的預設開關也能集中調整。
- 主管仍覺得 `Terrain Remaked` 在 Cesium 版偏暗；已把預設改成偏展示用途：
  - `lightIntensity` 從 4.2 提到 6.0，`imageBasedLighting` 從 1.45 提到 2.1，`modelLightBoost` 從 1.35 提到 1.75。
  - `shadowDarkness` 新增並預設 0.12，降低 Cesium shadow map 對模型立面的壓暗。
  - 新增 `displayBrightness` / `displayContrast`，原始材質模式也會套 viewer 端 display boost CustomShader；這只影響 HTML viewer 顯示，不改 b3dm / glb / texture 檔。
- 使用者要求陰影暗度統一減少 40%；已將 `shadowDarkness` 從 0.12 調成 0.072，並新增 `shadowLift: 0.4` 讓 viewer 端 shader 對低亮部做一致補光，避免只有 Cesium 投影變淡、建物背光面仍過黑。

### 2026-05-29 Cesium 陰影與原色校正

- 使用者回報上一版「陰影關閉會過曝、陰影開啟又太黑，模型顏色不對」。
- 重新檢查後確認：Cesium `shadowMap.darkness` 是陰影中的最低可見度，數值越高陰影越亮；上一版把 `0.12` 乘 0.6 變成 `0.072` 反而讓陰影更黑。
- 另一個問題是 `displayBrightness` / `shadowLift` 的 CustomShader 會把深色材質往白色混合，造成貼圖與立面顏色被洗掉。
- `out\html_template\config.js` 與 `index.html` 預設改回保色取向：
  - `lightIntensity: 3.8`
  - `imageBasedLighting: 1.25`
  - `modelLightBoost: 1.1`
  - `displayBrightness: 0`
  - `displayContrast: 1.0`
  - `shadowDarkness: 0.55`
  - `shadowLift: 0`
- 原始材質模式在 display/shadow lift 都為 0 時不再套 CustomShader，讓 Cesium 優先保留 GLB/B3DM 原貼圖顏色；陰影亮度改由 `shadowMap.darkness` 控制。
- 高版 Cesium template 回填後一度把 `water` 預設開回來，會用透明水面覆蓋場景並造成泛白；已恢復 `water: false`，`index.html` 無 config 時的 fallback 也改成水波預設關。
- 使用者確認保色版仍偏暗；保留 `displayBrightness: 0` / `shadowLift: 0` 不用洗白 shader，改以環境補光微調：
  - `lightIntensity` 從 3.8 提到 4.4
  - `imageBasedLighting` 從 1.25 提到 1.55
  - `modelLightBoost` 從 1.1 提到 1.25
  - `shadowDarkness` 從 0.55 提到 0.68，讓陰影面更透但保留陰影形狀。
- 與 `index_three.html` 同角度比較後，使用者覺得 Three 的畫質與亮度更自然；Cesium 版新增 `ambientFill: 0.16`。
  - `ambientFill` 以原材質顏色加少量 emissive，模擬 Three.js 的環境補光。
  - 與 `displayBrightness` / `shadowLift` 不同，它不把暗色混成白色，主要改善背光面過暗與玻璃格線悶黑。
  - 支援 URL query：`ambientFill` / `ambient-fill` / `fillLight` / `fill-light`。

### 2026-05-29 Sketchfab 光影 preset

- 使用者提供 Sketchfab 原始模型頁 `Procedural City 5`，要求 `index_three.html` 與 `index.html` 盡量抄原站光影。
- 已從 Sketchfab embed HTML 的 `js-dom-data-prefetched-data` 解析公開 viewer 設定：
  - background color: `[0.86667, 0.86667, 0.86667]`
  - environment: enabled, exposure `1.2`, lightIntensity `5`, rotation `5.5417`
  - postProcess: TAA enabled、SSR enabled、SSAO enabled（radius `7.5637`、intensity `0.6927`）、sharpen `0.2`
  - toneMapping: enabled, method `filmic`, exposure `1`
  - model lighting: `lighting.enable = false`，材質側大量啟用 Matcap / EmitColor；因此主要觀感不是 GIS 太陽直射，而是環境光、Matcap、film tone 與 AO。
- `out\html_template\config.js` 新增 `visualPreset: "sketchfab"`，並把 Three / MapLibre Three / Cesium 預設往 Sketchfab 方向調整。
- Three 系列 viewer：
  - 支援 `backgroundColor`、`toneMapping`、`toneMappingExposure`、`ambientIntensity`、`directionLightIntensity`、`fillLightIntensity`。
  - 預設使用灰色背景 `#dddddd`、ACES Filmic tone mapping、exposure `1.2`、HemisphereLight + warm/cool/fill directional lights，模擬 Sketchfab environment lighting。
- Cesium viewer：
  - 預設灰色背景 / globe base `#dddddd`。
  - `toneMapping: "filmic"`，`imageBasedLighting: 2.35`，`modelLightBoost: 1.35`，`ambientFill: 0.24`。
  - Sketchfab preset 下預設關閉 atmosphere / sun / shadow，避免 Cesium 的 GIS 太陽直射把模型帶回白天 BIM 觀感；保留 `sun` / `shadow` query 與 config 可手動開回。

### 2026-05-29 環境補光與既有水痕反射

- 使用者指出模型地面本身已有水痕貼圖，問題不是缺一層水面，而是 Cesium / Three 對既有濕痕的反射與各角度亮度不足。
- `out\html_template\config.js` 新增可調參數：
  - Cesium：`reflectionBoost`、`reflectionRoughness`、`cameraFillLight`、`cameraFillLightIntensity`。
  - Three / MapLibre Three：`reflectionBoost`、`reflectionRoughness`、`cameraFillLightIntensity`。
- Cesium `index.html`：
  - 在 Sketchfab preset 下預設啟用跟隨相機方向的柔和 `DirectionalLight`，改善繞模型瀏覽時背光面忽暗的問題。
  - 原始材質 CustomShader 增加 `specular` boost 與 roughness 上限，讓既有水痕/濕地面貼圖吃到更多環境高光，而不是覆蓋一大片透明水面。
  - 支援 URL query：`reflectionBoost`、`reflectionRoughness`、`cameraFillLight`、`cameraFillLightIntensity`。
- Three / MapLibre Three：
  - 載入 `RoomEnvironment` 產生 scene environment map，讓 PBR 材質有可反射的環境來源。
  - 對載入的 tile material 套用 `envMapIntensity`、roughness 上限與輕微 metalness，提升既有濕痕/玻璃高光。
  - 新增 camera fill light，讓瀏覽角度改變時亮度更穩。
- 驗證時曾抓到 Cesium `CustomShader` fragment compile error：`u_reflectionBoost` / `u_reflectionRoughness` 在 display boost shader 被引用但未宣告；已補齊 uniforms 後重測載入正常。

### 2026-06-01 金門大橋 IFC surface rendering 材質色

- 使用者提供 `CJ02-金門大橋_F03_20260529test.ifc`，Autodesk Viewer 可看到材質/樣式，但本工具輸出的 GLB 近似 fallback 灰白。
- 調查確認 IFC 內有 `IFCCOLOURRGB` / `IFCSURFACESTYLERENDERING` / `IFCSURFACESTYLE` / `IFCSTYLEDITEM`；舊版 `conversion_report.json` 顯示 `style_item_count: 0` 且警告 `4 features 使用 fallback 顏色`。
- 根因：`StyleTable::from_index` 只解析 `IFCSURFACESTYLESHADING`，沒有解析同樣常見的 `IFCSURFACESTYLERENDERING`，導致 Autodesk 能讀到的 item-level style 在本工具中被漏掉。
- 修正：
  - `src\model.rs` 將 `IFCSURFACESTYLESHADING` 與 `IFCSURFACESTYLERENDERING` 都納入 style color lookup。
  - `tests\core.rs` 新增 `style_table_resolves_ifc_surface_style_rendering_rgb`，用最小 IFC 片段覆蓋 rendering style chain。
- 驗證：
  - 先看見新測試在修正前失敗：`color_for_item(99)` 為 `None`。
  - 修正後 `cargo test --test core`：34 passed。
  - 使用 release 版重轉 `CJ02-金門大橋_F03_20260529test.ifc` 到 `out\CJ02-金門大橋_F03_20260529test`，新 `conversion_report.json` 顯示 `style_item_count: 204`、`warnings: []`。
  - 輸出的 flat GLB primitive 含 `COLOR_0`，metadata 內有 3 組 IFC style 色：`0.7529`、`0.4706`、`0.0` 灰階色。

### 2026-06-01 Cesium skybox 導致橋梁 viewer 偏暗

- 使用者回報金門大橋 Cesium viewer 整體超暗，截圖顯示 `sketchfab` preset 下太陽 / 大氣 / 陰影 / 水波皆關閉，但背景仍露出黑色星空。
- 根因：`index.html` 使用 `skyBox: undefined` 以保留 Cesium 預設 scene 物件，但這不會關閉預設星空；當大氣關閉時，星空會蓋過我們設定的淺灰 `scene.backgroundColor`，造成橋梁灰階 IFC 在視覺上變暗。
- 修正：`out\html_template\index.html` 在套用 Cesium visual preset 與環境切換時明確執行 `viewer.scene.skyBox.show = false`，讓大氣關閉時顯示淺灰背景，避免落回黑色宇宙背景。
- 已同步修到目前輸出資料夾 `out\CJ02-金門大橋_F03_20260529test\index.html`，方便直接重新整理檢查。
- 後續用 browser 實測確認黑色 skybox 消失，但橋梁仍像被半透明水面/地球蓋住；檢查 `ifc_info.json` 發現 WGS84 高程範圍約 `-51m` 到 `78m`，而 `underground: "auto"` 原本只對 GLB 輸出自動開 `透地 ON`。
- 修正：Cesium template 會讀 `ifc_info.json.coordinate_info.wgs84_bounds_min.height`；若低於 `-0.5m` 且 `underground` 為 `auto`，自動開啟 `透地 ON`，避免跨海橋、基礎或地下段被地球/水面深度遮住。

### 2026-06-01 Cesium 晴天展示 preset

- 使用者覺得金門大橋預設畫面像陰天、偏沉，希望使用者一開頁面就有清晰、舒服、大晴天的觀感。
- `out\html_template\config.js` 的 Cesium 區塊改成晴天展示預設：
  - `visualPreset: "sunny"`、`sun: true`、`atmosphere: true`、`shadow: false`、`water: false`、`time: "12:00"`。
  - 背景 / globe base 改為淡晴天藍 `#c8f2ff` / `#f2fbff`。
  - 光照改為 `lightIntensity: 5.2`、`modelLightBoost: 1.55`、`ambientFill: 0.22`、`toneMapping: "pbrNeutral"`、`displayBrightness: 0.06`、`displayContrast: 1.08`，提高可讀性但不改 tiles/glb 材質本體。
- `index.html` 支援 `sunny` / `daylight` / `clear-day` visual preset 名稱。
- 水波材質調淡：降低透明水面 alpha、振幅與高光，避免開啟水波時整個畫面被濁藍層壓暗。
- 三個 viewer HTML (`index.html` / `index_three.html` / `index_maplibre_three.html`) 改為用頁面 `?v=` 載入 `config.js?v=...`，避免使用者改完 `config.js` 後瀏覽器仍吃快取舊設定。
- 已同步改到目前輸出資料夾 `out\CJ02-金門大橋_F03_20260529test`；browser DOM snapshot 驗證預設為 `透地 ON`、`太陽 checked`、`大氣 checked`、`陰影 unchecked`、`水波 unchecked`、時間 `12:00`。

### 2026-06-01 Cesium 選取樣式改淡藍

- 使用者回報點選模型後整片土黃/黃綠高亮太強烈，希望改成微微半透明與藍色邊緣框線。
- `out\html_template\index.html` 的 selected overlay style 從 `color('#fef08a', 1.0)` 改成 `color('#38bdf8', 0.15)`。
- 新增 Cesium silhouette/edge-detection selection outline：使用 `PostProcessStageLibrary.createEdgeDetectionStage()`，外框色 `#38bdf8`，選取時綁到 selected overlay tileset，清除選取時移除 target。
- 已同步改到目前輸出資料夾 `out\CJ02-金門大橋_F03_20260529test\index.html`。
- 使用者後續希望「本體不要淡藍半透明，只用選取輪廓，輪廓線藍色 2px」。
- 調整後一般點選時不再隱藏主 tileset 的被選 feature，也不顯示 selected overlay；原本材質完整保留，只把 silhouette target 綁到被點選的原始 feature。
- selected overlay 僅在 `爆炸` 或 `移出` 值大於 0 時顯示，避免普通選取產生半透明色塊。
- 輪廓 `edgeStage.uniforms.length` 從 `0.012` 調為 `0.02`，視覺上更接近 2px 藍色外框。

### 2026-06-01 Cesium IFC 報表 404 與選取 zoom crash

- 使用者回報 IFC viewer console 出現 `glb_3dtiles_report.json 404`，且點選模型後再滾輪 zoom-in 偶發 `TypeError: Cannot read properties of undefined (reading 'destroy')` 導致 Cesium 停止 render。
- 根因判斷：
  - IFC 輸出有 `ifc_info.json`，不一定會有 GLB 專用的 `glb_3dtiles_report.json`；原本載入順序先探測 GLB report，所以 IFC 頁面會多打一個 404。
  - 前一版使用 Cesium post-process silhouette，`edgeStage.selected` 綁定 picked `Cesium3DTileFeature`；3D Tiles 在拉近/換 tile 時 feature 生命週期可能被回收，容易讓 post-process 在後續 render/pickPosition 階段碰到已失效物件。
- 修正：
  - `index.html` 改為先讀 `ifc_info.json`；若確認為 IFC 輸出，就不再探測 `glb_3dtiles_report.json`。
  - 移除 `PostProcessStageLibrary.createEdgeDetectionStage()` / `createSilhouetteStage()` 選取外框。
  - 一般選取改用第二份 selected overlay tileset，只顯示被選 feature 的藍色 debug wireframe，主模型本體保留原材質、不套淡藍半透明。
  - 爆炸/移出時仍使用 selected overlay 的淡藍半透明實體，讓分離操作可讀。
- 已同步改到目前輸出資料夾 `out\CJ02-金門大橋_F03_20260529test\index.html`，方便直接重新整理驗證。

### 2026-06-01 金門大橋 Autodesk Viewer / Cesium 切割線落差調查

- 使用者對照 Autodesk Viewer 與本工具 Cesium viewer，懷疑 IFC -> Mesh 過程過度三角化，尤其橋塔表面在 Cesium 選取線框下出現大量不規則三角線。
- 調查確認本工具不是 IfcOpenShell pipeline，而是 Rust 直接解析 IFC STEP / BREP：
  - `IFCMAPPEDITEM -> IFCSHAPEREPRESENTATION(... 'Brep', ...) -> IFCFACETEDBREP`。
  - `mesh_shell()` 對 `IFCFACE` 的 outer `IFCPOLYLOOP` 做 fan triangulation。
- 針對 `CJ02-金門大橋_F03_20260529test.ifc` 橋塔兩個 representation 做 quick mesh report：
  - TYPE 23：74 個 BREP item、58,694 個 IFC face、64,544 個 fan triangles；其中 57,387 個 IFC face 本身已是三角形。
  - TYPE 24：71 個 BREP item、56,679 個 IFC face、62,188 個 fan triangles；其中 55,352 個 IFC face 本身已是三角形。
  - fan triangulation 只約 1.10 倍，不是主要爆量來源；大量三角面已存在於 IFC faceted BREP。
- 線框落差的主要原因更像 viewer edge policy：
  - Cesium selected overlay 目前用 `debugWireframe`，會畫所有 triangle edge。TYPE 23 約 193,632 條 triangle edge。
  - 若用「共平面 shared edge 隱藏、只保留 crease edge」估算，TYPE 23 只需約 24,902 條乾淨 edge，debug wireframe 約是乾淨 edge 的 7.8 倍。
  - Autodesk Viewer 畫面看起來更像「crease / boundary edge overlay」，不是 raw triangle wireframe。
- 後續更接近 Autodesk Viewer 的方向：不要把 selected overlay 當 triangle wireframe；改做 mesh diagnostic report + crease edge overlay（角度閾值保留硬邊、共平面內部邊隱藏），必要時再評估 coplanar merge / quad recovery。

### 2026-06-01 Mesh Diagnostic Report + Clean Edge Overlay

- 依使用者確認的下一步，先做診斷與選取顯示，不改 GLB mesh geometry、vertex、triangle，也不改原始 IFC 幾何。
- 轉檔端新增 `mesh_diagnostic_report.json`：
  - 每個 product 記錄 `ifc_step_id`、name、IFC type、representation type、triangle count、unique edge count、boundary / crease / coplanar shared / item boundary / product boundary edge count、material/color count。
  - 另列 top triangle-heavy products，方便快速找出被三角化最多的物件。
- 轉檔端新增 `clean_edges/edges_<ifc_step_id>.json`：
  - 隱藏共平面 shared edge。
  - 保留 boundary edge、角度突變 crease edge（目前 25 度）、item/product boundary edge。
  - 供 viewer 畫選取 overlay 使用，與 GLB 本體分離。
- `out\html_template\index.html` 新增選取邊線模式：
  - `none`
  - `clean`（預設）
  - `allTriangles`（debug only）
- Cesium 一般選取不再預設使用 selected overlay 的 `debugWireframe`；`clean` 模式改以 `PolylineCollection` 畫 `clean_edges` 的藍色 2px 邊線。
- `allTriangles` 模式保留 Cesium `debugWireframe`，只作為診斷比較用。
- 已用 release 版重轉 `CJ02-金門大橋_F03_20260529test.ifc` 到 `out\CJ02-金門大橋_F03_20260529test`，並同步新版 `index.html` / `config.js`。
- 目前金門橋診斷結果：
  - product count：4。
  - triangle count：167,852。
  - all triangle edge count：503,556。
  - unique edge count：251,630。
  - clean edge count：26,838。
  - coplanar shared edge count：224,792。
  - 代表 clean overlay 約只剩 raw triangle edge 的 5.3%，能明顯降低橋塔選取時的雜亂三角線。
- 驗證：
  - `cargo test --test core`：35 passed。
  - Browser 實測目前輸出頁面預設 `edgeMode=clean`，可切到 `All Triangles (debug)` 再切回 `Clean`，無 console error。
  - Browser 實測點選 TYPE 23 橋塔後滾輪 zoom-in / zoom-out，無 Cesium render error panel、無 console error。

### 2026-06-01 Autodesk-like preset 最小可用版

- 依使用者限制，本輪只改前端展示設定 / config / UI，不改轉檔端、不改 smooth angle、不做 mesh simplification，也不重構 viewer 架構。
- 已確認 clean edge 入口存在：`showCleanEdgeOverlayForFeature()`、`renderCleanEdgeOverlay()`、`setEdgeMode()`。
- `out\html_template\config.js` 新增：
  - `displayPreset: "default"`，可切 `default | autodesk`。
  - `edgeScope: "selected"`，可切 `selected | all`。
  - `edgeColor`、`edgeWidth`，預設仍維持亮藍 2px。
- `out\html_template\index.html` 新增 UI：
  - 「展示」：原始模式 / Autodesk-like。
  - 「邊線」：無 / cleanSelected / cleanAll / All Triangles(debug)。
- Autodesk-like preset 行為：
  - 材質切到 `Autodesk 灰階`，以中性灰 clay material 壓過原本顏色。
  - clean edge 改深灰 `#4b5563`、線寬 1px。
  - 預設切到 cleanAll；仍讀 `clean_edges/*.json`，所以隱藏三角面內線，只保留 boundary / crease / item/product boundary。
  - `All Triangles(debug)` 仍需手動切換，Autodesk-like 不會自動打開 triangle debug wireframe。
- 已同步新版 `index.html` / `config.js` 到 `out\CJ02-金門大橋_F03_20260529test`。
- Browser 驗證：
  - 預設載入仍是 `displayPreset=default`、`material=original`、`edge=cleanSelected`。
  - 切到 Autodesk-like 後變成 `displayPreset=autodesk`、`material=autodesk`、`edge=cleanAll`。
  - cleanSelected / cleanAll / allTriangles(debug) 都可切換，無 Cesium error panel、無 console error。

### 2026-06-01 Autodesk-like preset 黑底修正

- 使用者回報 Autodesk-like 畫面仍不像 Autodesk Viewer，洞口後方顯示黑底，導致橋塔拱洞視覺更像三角形。
- 根因：Autodesk-like 雖然隱藏 globe / water，但仍未強制關閉 Cesium skyAtmosphere / sun / moon；隱藏 globe 後背景露出黑色渲染底，不是 Autodesk Viewer 的淺灰 studio 背景。
- 修正：
  - `applyDisplayPresetVisuals()` 在 Autodesk-like 模式強制關閉 skyBox、skyAtmosphere、sun、moon、globe、water。
  - Autodesk-like 背景固定為淺灰白 `#eef3f6`。
  - default 模式仍走原本 sky / globe / water / map 行為。
- 已同步新版 `index.html` 到 `out\CJ02-金門大橋_F03_20260529test`。

### 2026-06-01 IFC 凹形 polyloop 三角化修正

- 使用者指出金門橋橋塔拱洞仍不像 Autodesk Viewer，懷疑不是 viewer 顯示，而是轉檔時幾何已錯。
- 重新檢查 `CJ02-金門大橋_F03_20260529test_flat.glb` 的 TYPE 23 橋塔，確認拱洞區域存在大量跨洞的大三角形：
  - 修正前，橋塔拱洞 bbox 內有 144 個大面積 XZ 投影三角形。
  - 多個三角形共用同一個起點一路扇形展開，證實是 `mesh_shell()` 對 `IFCFACE` outer `IFCPOLYLOOP` 做 fan triangulation，遇到凹形輪廓時把洞補掉。
- 新增 TDD 測試 `concave_polyloop_does_not_emit_triangles_across_opening`：
  - 建立一個 U 形凹形 `IFCPOLYLOOP`。
  - 舊 fan triangulation 會產生跨過開口的三角形，測試先失敗。
- 修正 `src\geometry.rs`：
  - 凸形 polyloop 仍沿用原本 fan triangulation，避免不必要改動。
  - 凹形 polyloop 改用平面投影 + ear clipping triangulation。
  - 只改 IFC face 三角化，不做 mesh simplification、不改原始 IFC、不改 GLB vertex/triangle 之外的 viewer overlay 邏輯。
- 驗證：
  - `cargo test`：全部通過。
  - release 版重轉 `CJ02-金門大橋_F03_20260529test.ifc`。
  - 修正後同一橋塔拱洞 bbox 內大面積 XZ 投影三角形數量變成 0。
  - 新輸出已同步 `out\html_template` 的 `index.html` / `config.js` / three viewer 到 `out\CJ02-金門大橋_F03_20260529test`。

### 2026-06-01 金門橋橋面標線 / 面層缺漏調查與修正

- 使用者回報同事表示橋面有泊油路面與畫線，但目前轉出模型看起來缺少。
- 先查 IFC 原始資料：
  - `IFCIMAGETEXTURE`、`IFCSURFACESTYLEWITHTEXTURES`、`IFCTEXTURECOORDINATE`、`TEXTURE`、`IMAGE` 數量皆為 0。
  - 代表這份 `CJ02-金門大橋_F03_20260529test.ifc` 沒有帶 bitmap 貼圖；工具無法從 IFC 還原不存在的 asphalt texture。
  - IFC 內只有 3 組 `IFCCOLOURRGB` / 3 組 surface style，橋面主體 `第十單元_橋台節塊` 只有單一灰色 surface color。
- 進一步查到兩個橋面附近物件原本被跳過：
  - `一般模型 42`：`IFCEXTRUDEDAREASOLID:IFCARBITRARYPROFILEDEFWITHVOIDS`
  - `一般模型 43`：`IFCEXTRUDEDAREASOLID:IFCARBITRARYPROFILEDEFWITHVOIDS`
  - 這兩個可能是同事畫的薄面 / 標線類幾何，但舊版只支援 circle profile swept solid，因此未轉出。
- 新增支援：
  - `IFCARBITRARYCLOSEDPROFILEDEF`
  - `IFCARBITRARYPROFILEDEFWITHVOIDS`
  - 支援 `IFCPOLYLINE` 外框與 holes，使用 hole bridge + ear clipping 做 cap，並建立外框 / 洞壁側面。
- 測試：
  - 新增 `arbitrary_profile_with_voids_extrusion_generates_mesh`，先確認舊版會跳過，修正後會產生含洞 cap 與側面 mesh。
  - 更新 unsupported fixture，避免已支援的 arbitrary profile 繼續被當作 unsupported。
  - `cargo test`：全部通過。
- 已用 release 版重轉 `CJ02-金門大橋_F03_20260529test.ifc`：
  - `unsupported_geometry_report.json`：`feature_count` 由 4 變 6，`unsupported_items` 變空。
  - `ifc_geometry_items.csv` 中 `一般模型 42/43` 已標示 supported true。
  - Browser 驗證項目列表顯示 `6 組 / 6 件`，包含 `一般模型 42`、`一般模型 43`，無 console error。
- 注意：Autodesk-like preset 會把材質壓成灰階 clay 顯示；若要檢查來源顏色，需切回「原始模式 / 原始材質」。但這份 IFC 本身仍沒有影像貼圖資料。

### 2026-06-01 Export-time Clean Edge Overlay

- 使用者要求 clean edge 不再由 Cesium runtime 即時計算 cleanAll，而是在轉檔階段預先分析 mesh edge 並輸出 overlay。
- Rust 轉檔端新增：
  - `EdgeDiagnosticOptions`，預設 crease angle 改為 30 度、短邊過濾 `min_edge_length = 0.01`。
  - edge 分類新增 material boundary；不同材質 / 顏色交界會保留。
  - `mesh_diagnostic_report.json` 補上 candidate edge、material boundary、removed short edge 等統計。
  - 轉檔時額外輸出 `clean_edges.glb`，使用 glTF `LINES`，不改動原本 GLB / B3DM mesh geometry。
  - 新增 `export_report.json`，記錄 clean edge overlay 的 source triangle、candidate、boundary、crease、coplanar removed、short removed 等統計。
- Viewer template 更新：
  - `config.js` 預設 `edges: true`、`cleanEdgeUrl: "clean_edges.glb"`、`edgeScope: "all"`、`edgeColor: "#000000"`、`edgeOpacity: 0.65`、`edgeWidth: 1`。
  - `index.html` 的 cleanAll 改載入 `clean_edges.glb`；不再抓全部 `clean_edges/*.json` 組 runtime polyline。
  - 保留 cleanSelected 讀單一 product edge JSON，debug mode 才使用 allTriangles。
  - 新增邊線透明度 slider，預設 65%。
  - camera moving 時暫時隱藏 clean edge，idle 300ms 後恢復。
  - 支援 URL `?edges=1` / `?edges=0`，`edges=0` 會讓 UI 預設為無邊線且不載入 `clean_edges.glb`。
- 實測重轉 `CJ02-金門大橋_F03_20260529test.ifc`：
  - `clean_edges.glb` 大小約 614 KB。
  - `export_report.json`：source triangles 168,886；candidate edges 252,692；clean edges 25,540；removed coplanar edges 226,733；removed short edges 419。
- 驗證：
  - `cargo test`：全部通過。
  - Browser 檢查 `edges=1` 載入 `clean_edges.glb`；UI 預設 cleanAll、opacity 65%。
  - Browser 檢查 `edges=0` 未載入 `clean_edges.glb`，UI 為 none，無 console error。

### 2026-06-01 IFC material association metadata 修正

- 使用者回報 Autodesk Viewer 在橋面物件可看到 `Materials: 預設新材料`，但本工具轉出的 viewer 屬性面板沒有。
- 根因確認：
  - 該值不是 Pset，而是標準 IFC material association。
  - 金門橋 IFC 內有 `IFCRELASSOCIATESMATERIAL(...,(#519967,#519981),#519974)`。
  - `#519974=IFCMATERIALLIST((#519968,#519969))`，其中 `#519969=IFCMATERIAL('預設新材料')`。
  - 舊版只輸出 `style_id/color_rgba/psets_json`，沒有解析 `IFCRELASSOCIATESMATERIAL`。
- 修正：
  - `src/convert.rs` 新增解析 `IFCRELASSOCIATESMATERIAL`、`IFCMATERIAL`、`IFCMATERIALLIST` 及其他 `IFCMATERIAL*` 容器。
  - 支援從 product 直接關聯或 type 關聯取得材料名稱。
  - metadata / GLB extras / B3DM batch table 新增：
    - `materials`：逗號串接的人類可讀材料名稱。
    - `material_names`：材料名稱陣列。
  - 過濾 `<Unnamed>`，避免 Autodesk 不顯示的匿名材料污染屬性。
- 測試：
  - 更新 `revit_like_ifc_wall_converts_to_flat_and_smooth_glb_with_metadata`，先讓缺 `materials` 的舊行為紅燈，再補實作轉綠。
  - `cargo test`：全部通過。
- 實測重轉 `CJ02-金門大橋_F03_20260529test.ifc`：
  - `metadata.json` 中 `ifc_step_id=519981` 已出現 `materials: "預設新材料"`、`material_names: ["預設新材料"]`。
  - `tiles/tile_0004.b3dm` / `tiles/tile_0005.b3dm` batch table 也已包含相同材料欄位，viewer 點選物件後可顯示。

### 2026-06-01 Cesium renderError `destroy` crash 修正

- 使用者回報 `edges=0` 時仍很容易出現 `TypeError: Cannot read properties of undefined (reading 'destroy')`，Cesium render loop 停止。
- 系統化追查後確認 stack 對到 Cesium 1.141 的 `DynamicEnvironmentMapManager`，不是 `clean_edges.glb` 本身：
  - Cesium 在 `environmentMap / backgroundColor / atmosphere dynamicLighting` 改變時會 reset dynamic environment map。
  - 本 viewer 最近加入晴天光影、背景色、HDR、tonemapper、IBL 與 Autodesk-like 切換，會提高該 async compute queue race 的機率。
- 最小修正：
  - `out/html_template/index.html` 對所有 `Cesium3DTileset.fromUrl` 加上 `environmentMapOptions: { enabled: false }`。
  - 載入 main / selected / highlight tileset 後呼叫 `disableDynamicEnvironmentMap(tileset)`，保險關閉 `environmentMapManager.enabled`。
  - `clean_edges.glb` 的 `Cesium.Model.fromGltfAsync` 也加同樣 option，避免 edge overlay 觸發同一路徑。
  - 保留 HDR、tonemapper、`imageBasedLightingFactor`、`lightColor`、PBR custom shader，不用關掉整體材質亮度來避錯。
- 測試與驗證：
  - 新增 `cesium_template_disables_dynamic_environment_maps_without_disabling_lighting`，鎖住關閉 dynamic environment map 且保留 lighting 的 template 行為。
  - Browser 重整 `edges=0` 與 `edges=1` 後拖曳 / zoom，status 維持 `Loaded: tileset.json`，console 無新 error/warn。
  - 已同步修正後的 `index.html` 到 `out\CJ02-金門大橋_F03_20260529test`。

### 2026-06-01 金門橋 Viewer showcase / cleanAll / 水波修正

- 使用者提供 `CJ02-金門大橋_F03_20260529test2.ifc`，同事表示可能匯入更多路面材質；本次重新調查後確認：
  - `test2.ifc` 仍沒有 `IFCSURFACETEXTURE`、`IFCIMAGETEXTURE`、`IFCTEXTURECOORDINATE` 或影像路徑。
  - 兩份金門橋 IFC 都是 4 個 material、3 個 surface style、3 個 `IFCCOLOURRGB`、6 個 product、160 個 `IFCFACETEDBREP`。
  - 橋面 `預設新材料` 已可作為材料 metadata 顯示，但不是影像貼圖；泊油與標線若要更明顯，只能做可關閉的展示輔助。
- `out/html_template/config.js` 新增：
  - `displayPreset: "default" | "autodesk" | "showcase"`。
  - `cleanEdgeRenderer: "jsonPolyline"`，cleanAll 預設改走 `mesh_diagnostic_report.json` + `clean_edges/*.json` 的預先計算邊線。
  - `waterPreset: "off" | "subtle" | "showcase"`。
  - `roadSurfaceFallback` / `roadLineFallback`，明確標示為 visual aid，不污染原始 BIM metadata / GLB / B3DM。
- `out/html_template/index.html` 更新：
  - 新增 `展示美化` preset，會開啟乾淨邊線、水波、路面輔助與標線輔助。
  - cleanAll 不再依賴 glTF `LINES` 的 1px 線寬；預設改用 export-time JSON clean edge 以 Cesium `PolylineCollection` 顯示，保留 GLB overlay 作 fallback。
  - 修正初始 zoom / camera moving 後 `cleanEdgeCameraHidden` 可能卡住的問題；pointer cancel / idle 後會恢復 clean edge。
  - 新增 `路面輔助`、`標線輔助` UI toggle；用 `ifc_info.json` 推估橋面主軸，疊加泊油色 corridor 與車道線 polyline。
  - 水面高度改由 `ifc_info.json` / 海平面推估，`showcase` 水波提高 specular、振幅與動畫速度，但保持半透明以避免遮住橋。
- 已同步 `index.html` / `config.js` 到 `out\CJ02-金門大橋_F03_20260529test` 供 IIS / localhost 驗證。
- 測試：
  - 新增 `cesium_template_exposes_showcase_visual_aids_and_json_clean_edges`，先紅燈確認缺少 showcase / visual aid / JSON clean edge 入口，再補實作轉綠。

### 2026-12-16 DWG 與 V8 DGN 彩色預覽

- 新增獨立 `cad-preview --input ... --output ...`，由 acadrust 0.6.9 及 ezdgn-core 0.3.2 本機讀檔，直接產出含頂點色的 linework.glb 及圖元 JSON。原有 ODA/DXF 盤點、IFC 法線與切磚流程保留。介面和限制見 docs/cad-preview.md。
- 淡江大橋原始資料盤點 8 支 DWG、656 支 DGN，663 種 SHA-256。8 支 DWG 都能產出幾何。P110-CO_Line 的 47 個模型空間圖元含 25 圓弧、11 輕量多段線、11 直線。ACadSharp 3.8.67 對照 97 個頂點與端點，WCS 最大差為 0，GLB 還原最大差約 0.000000393 m，三圖層色號及逐頂點顏色吻合。
- P110-CO.dwg 展開後 393 個 3DSOLID 的 11,937 條邊界均有線段，包含 2,729 條交線樣條。另有 9 個 Polyface 網格，合計 174,118 線段及 180 三角面。ACIS 只畫邊界，未做實體曲面三角化。
- P110-CO.dgn 的 Default 和 Line 共 5,288 筆，顯示 1,873 筆、隱藏 167 筆、未支援 3,248 筆。Line 和 DWG 頂點、端點雙向最近距離小於 0.000001 m。DGN 依圖元和 Level 色號近似配色，未還原專案色表、共享元件、外參及完整曲面，未驗證絕對測量定位。另抽查 10 支 DGN 有 4 支可出線稿，未批次轉全部 DGN。
- `cargo test --release --locked --no-fail-fast` 共 175 項通過，含 9 項 CAD 測試。未另外啟動 Revit。新增模組 rustfmt 通過，Clippy 仍有既有模組 15 項警告。Viewer 在 D:/mytools/3wa_3dviewer 的 main 整合，npm test 161 項通過，獨立包 release/3wa_3dviewer-preview-cad20261216-win-x64 實測 P110 兩支 DWG、一支 DGN、監測 DWG 及一般 GLB 各三次載入、旋轉、縮放、渲染記憶體計數。護欄 .dgn.i.dgn 缺 Dgn~S 時顯示中文錯誤。未動 working 版或 Windows 檔案關聯。
- 報表、檔案 SHA、獨立核對資料、離線示範與 final-*.json.png 畫面保留於 out/dwg-research-20261216。重新計算 8 支 DWG 與兩支 Viewer 測試 DGN 的原檔 SHA-256 均符合盤點資料。未發布或簽入。

### 2026-12-16 P110-CO.dwg 實體著色與檢查

- `cad-preview` 以共用邊界、UV 約束三角化、奇偶裁切及曲面法線處理 ACIS 平面、圓柱、圓錐、環面及部分 NURBS。加入 Spade 2.15.1。投影或裁切失敗時保留可繪邊界及未完成原因，實體著色超過 1,200 萬頂點則整張圖改用實體線框重試。IFC 法線、邊緣線、ODA 盤點與 DGN 實體支援範圍未變。
- 淡江 DJB-M-MB-P110-CO.dwg（SHA-256 FD3978775A5FA7D6529D6180FC657B3814082007CB407E9539EF31C392582E05）展開後顯示 402/402 個圖元，393 個實體的 5,784 個面產生 434,092 個三角面，另 9 個 Polyface 共 180 個三角面。8 種顏色逐頂點比對吻合。與前版同圖 393 個實體邊界點比對，GLB 精度下距離為 0。輸出座標捨入時略去 12 個重合頂點形成的退化三角面，393 個實體均無開口邊、超用邊或共邊方向衝突。未驗證與原廠核心的全曲面偏差、絕對定位及原始材質。
- 多次轉檔的 GLB SHA-256 一致（8F94B4733B0CAEC50848434696C369A172B5078E0543F25EB0A2F05BF0653679）。8 個 DWG 皆能產生預覽，監測、主橋、主橋塔在總頂點預算下退回實體線框，其他圖仍有部分未支援項目。P110-CO_Line 的 GLB 與前版位元組一致。Rust 全套 184 項通過，rustfmt 通過，Clippy 留存 15 個既有警告。未實際執行 Revit。
- 3wa_3dviewer 使用 CAD 專用斜射光及框景，npm test 162 項通過。獨立包 release/3wa_3dviewer-preview-acis20261216b-win-x64 實測 P110 DWG、_Line DWG、DGN、輸出 GLB 各三次載入與旋轉縮放。DGN 仍為部分線稿。輸出與驗證保留在 out/acis-p110-20261216。P110-CO-solid-preview.html 提供離線全圖、聚焦橋墩、頂部近景與外殼切換，後兩項使用本圖的座標及四個圖元路徑，僅供個案檢視。沒有覆寫工作版、變更檔案關聯、簽入或發布。

### 2026-12-16 DGN V8 實體與 DWG／DGN 本機 3D Tiles

- 延伸 cad-preview，處理 V8 複合圖元範圍、三次 B-spline、封閉圓柱和矩形擠出、Smart Solid 的 ACIS 與部分 Parasolid X_B、小端 12006 子集。使用 parasolid-core 0.4.2。依 type 34 建立此檔共享定義，逐一套用 type 35 的位置及方向。P120、P140 的子樹記錄數被當成直屬子數，按區間驗證後更正 540、1,102 筆父層，P110 不變。10 份 DGN 抽查有 8 份可出圖，2 份 .dgn.i.dgn 無法解壓，其他檔仍可能部分缺漏。
- DJB-M-MB-P110-CO.dgn 的 5,288 筆記錄整合為 449 個圖元，含 14 組共享定義、370 個實例、12 個 Pt_9194 吊環。單檔 GLB 共 339,840 三角面、452 線段。與同名 DWG 逐一配對 402 個封閉且朝外網格，外框最大分量差 0.64445 mm。16 件橘色深淺不同，DGN 色號為近似值。P110 DWG 的 GLB 與上次 SHA-256 相同。P110 DGN、兩支 DWG、監測 DWG 來源雜湊吻合盤點。
- 新增 cad-tiles 和 tools/verify_cad_tiles.py，分片保留完整圖元、局部雙精度原點、各片報表及大檔分區入口。P110 DGN 9 片、DWG 12 片，回組後與單檔外框最大差約 2.04 微米，零開口、過用邊、同向共邊、退化面及反向法線。局部浮點捨入位置不同，DGN 分片多保留 28 個極小面，DWG 多 12 個。尚未指定地理定位或驗證測量控制點，單層分磚未做 LOD，未改 IFC、邊緣線及 ODA 流程。
- ACIS 兩個整圓的參數尾差造成取樣相差一段，校正整圈取樣並按定向截面沿環面彎管細分，監測 DWG 的 9,504 件重複彎管逐一通過。大跨度圖磚內的微小零件曾產生共線三角面，依中心距離與物件尺寸補切。監測使用 --tile-target-bytes 33554432，共 46 片、6 區、8,712,051 三角面、314,624 線段。11,133 個宣告完整的 3DSOLID 通過網格檢查，370 個部分還原中 369 個仍有缺陷，嚴格 QA 回傳 1。另有 69 筆未支援、19,664 筆隱藏。直接開啟監測 DWG 仍因單檔預算退回實體線框，請用分區看著色。
- Rust 全套 199 項通過，含 33 項 CAD，rustfmt 通過、Clippy 原有 15 項警告，未執行 Revit。3wa_3dviewer npm test 163 項通過。release/3wa_3dviewer-preview-dgn20261216-win-x64 實測 P110 DGN、DWG、GLB、兩組 tileset、監測六區各三次載入，渲染面數、記憶體計數、旋轉和縮放通過。單檔 HTML 以 Electron 離線驗證 18 組畫面。結果、捷徑及報表位於 out/dgn-p110-20261216 與 out/cad-monitor-20261216。未覆蓋工作版、改檔案關聯、簽入或發布。
