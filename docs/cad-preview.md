# DWG 與 DGN 彩色預覽和 3D Tiles

`cad-preview` 在本機將一個圖檔轉成可旋轉、縮放的 GLB，並輸出圖元報表。它獨立於 IFC 轉 3D Tiles、ODA/DXF 盤點與資料庫發布流程。來源圖檔只讀，不會開啟圖面中的外部參照。

```powershell
cargo build --release --locked
.\target\release\ifc_to_3dtiles.exe cad-preview --input "D:\drawings\bridge.dwg" --output "out\bridge-dwg"
.\target\release\ifc_to_3dtiles.exe cad-preview --input "D:\drawings\bridge.dgn" --output "out\bridge-dgn"
```

- 使用新建或空的輸出資料夾。CAD 輸入上限為 256 MiB，預覽上限為 1,200 萬個頂點。全無可顯示幾何時回傳失敗，若已完成解析則保留 JSON 以便檢查。
- `linework.glb` 用局部公尺座標，線為 LINES，面為 TRIANGLES。COLOR_0 由 sRGB 轉為線性 RGB。內嵌節點將 CAD 的 Z 向上轉成 glTF 的 Y 向上。
- `dwg_report.json` 或 `dgn_report.json` 內的 `origin_wcs` 以圖面單位儲存。從節點變換前的 POSITION 還原原座標時，將各分量除以 `units_to_meters` 再加回原點。未指定座標系統，勿直接套用到地圖。
- `entity_count` 為 `rendered_count`、`hidden_count` 和 `unsupported_count` 的合計。已顯示但僅部分還原的圖元另計入 `partial_count`。數量僅涵蓋讀取器交付的記錄，另查 `metadata` 的略過與診斷資訊。
- 每個圖元保留 handle、型別、圖層、`color_rgb`、`color_source` 及線段和三角面範圍。起始位置以線段或三角面編號計，自 0 起算。DWG 展開的圖塊使用根 handle 加子圖元序號路徑，DGN 使用模型索引、元素 ID 和記錄索引。兩者均限本次檔案使用。

## 已實作範圍

| 格式 | 幾何及顏色 | 限制 |
| --- | --- | --- |
| DWG | [acadrust 0.6.9](https://docs.rs/crate/acadrust/0.6.9) 讀取模型空間。處理直線、圓弧、圓、橢圓、折線與 bulge、3DFACE、Polyface、部分 ACIS 3DSOLID 和可展開的內嵌圖塊。依 TrueColor、ACI 或圖層解析色彩，未解色彩使用白色。 | 實測 AC1027。圖塊最多 12 層，不處理陣列圖塊、外部參照、圖紙空間、字型和完整標註。部分單位未知時按 1 處理並標記 unit_assumed。 |
| DGN | [ezdgn-core 0.3.2](https://github.com/monozukuri-ai/ezdgn/tree/088e6449503f4be3b724b122fac4d9826bea80bf) 讀取 V8。合併相同單位的模型，支援直線、折線、輪廓、圓弧、橢圓與部分網格。依圖元或 Level 色號近似配色，未知色號用灰色。 | 支援部分三次 B-spline、封閉圓柱和圓台、矩形擠出、Smart Solid 及有名稱的共享元件。尚未還原專案色表、完整 ByCell 與外參。不同單位或缺少必要資料流的檔案可能無法預覽。未支援 V7。 |

Windows 版 3wa_3dviewer 可把此程式放在 `resources/cad/ifc_to_3dtiles.exe`，由 Viewer 以獨立暫存目錄呼叫並清理。開發環境則從相鄰 checkout 讀取 Release 版。封裝參見 Viewer 的 `docs/CAD.md`。

## DWG 實體著色

直線、橢圓與樣條邊界只取樣一次，相鄰面共用邊界點。在平面、圓柱、圓錐、環面和可解析的 NURBS 曲面上反求參數，以 Spade 2.15.1 做約束三角化，按跨過裁切環的奇偶性保留孔洞。平行整圈的圓柱壁另作接合。邊界及面內細分採 1 mm 的取樣判準，未保證全曲面最大誤差。GLB 的三角面保留原色，帶有逐頂點法線及雙面非金屬材質，線段維持無光照。

- 每個 3DSOLID 的 `details.face_count`、`tessellated_count` 和 `unmeshed` 分別記錄面數、成功數與未完成原因。`collapsed_triangles` 記錄轉成本地浮點座標後因頂點重合而移除的三角面數。
- 完整著色時省略重複線段。遇到不支援的曲面、開放邊界、投影失敗或取樣超限時，保留可解析的面與邊界並標示部分預覽。若超過總頂點上限，會重試整張圖的實體線框版本，並在 `metadata.solid_wireframe_budget_fallback` 註記。線框仍超限則回報失敗。
- 預覽使用圖元或圖層色，未還原逐面材質。圖元數與三角化成功數不能取代獨立的封閉性、外部參照及定位檢查。

## DGN 實體與共享元件

- V8 某些複合圖元的計數包含整個子樹。保留完整吻合的直屬關係，其餘按連續記錄範圍重建，檢查邊界和最大深度。只允許可驗證的 Cell 歸屬修正。模型報表的 `corrected_parent_count` 列出更正筆數。
- 依長度與順序接合 type 38/39 的 B-Rep。Smart Solid 支援內含 ACIS Binary 和部分 Parasolid。ACIS 可處理橢圓錐、雙橢圓生成的加總曲面、以兩個完整截面界定的環面彎管。彎管依面方向決定掃角。小型截面取樣以 0.1 mm 弦高為目標。
- [parasolid-core 0.4.2](https://crates.io/crates/parasolid-core/0.4.2) 處理可辨識的 X_B。小端 B 僅支援已核對的 12006 子集，每個實體最多 2 MiB。限單一封閉實體，處理部分平面、圓柱、錐面、環面、NURBS 及交線。檢查每條邊的配對和方向，以及有向體積。無法驗證的幾何保留可讀的顯示邊或列為未支援。
- type 34 共享定義在本次轉檔中解一次，type 35 實例套用各自的矩陣和原點。重名、奇異變換、超出宣告範圍時不猜測。GLB 會展開實例以保留每件的圖元範圍。原始記錄數見 `metadata.source_record_count`，消耗的直接子項索引見 `details.components`。共享元件附 `details.shared_cell` 和 `definition_id`。
- DGN 色彩從圖元、共享定義或 Level 色號估算。不能用其他匯出檔的顏色判定 DGN 原始色表。兩個模型若用不同取樣密度，三角面數可能不同。

## 本機 3D Tiles 1.1

```powershell
.\target\release\ifc_to_3dtiles.exe cad-tiles --input "D:\drawings\bridge.dgn" --output "out\bridge-tiles"
.\target\release\ifc_to_3dtiles.exe cad-tiles --input "D:\drawings\large.dwg" --output "out\large-tiles" --tile-target-bytes 33554432
```

- 輸入與空目錄限制沿用 `cad-preview`。整張圖上限 4,800 萬頂點，超限即報錯，不將整張圖改成線框。先在記憶體解析幾何，依圖元中心沿跨度最大的軸切分，盡量讓細小零件靠近分片中心。每片預設目標 8 MiB，是幾何資料估算值，接受 1 KiB 到 256 MiB。圖元不可拆開，因此有可能超過目標。每片最多 1,200 萬頂點，最多 4,096 片。
- 根目錄 `tileset.json` 為完整入口，只有一層 GLB 子磚，沒有簡化層級。根節點是局部公尺座標，Z 向上，未指定地理座標系。每片使用自己的雙精度原點，位移為分片與根原點差乘上單位比例。局部 f32 捨入可能使分磚與單檔預覽保留的極小三角面數不同。
- `cad_report.json` 提供來源、原點、總數、`unrendered`、`tiles` 和 `zones`。每個 GLB 旁同名 JSON 保留圖元和幾何範圍，這些範圍只適用該片。分區依相鄰分片順序分組，每組約 192 MiB 以下、最多 112 片。若有多組，可在 3wa_3dviewer 開啟 `tiles/zone_000/tileset.json` 等分區入口，沿用原圖磚及其位置。單一過大物件仍可能超出 Viewer 上限。
- 進行地圖套疊前需確認原圖 CRS、基準和控制點。本機分區無法驗證測量定位，未更動 IFC、既有資料庫或上架流程。

## 驗證

```powershell
cargo test --release --locked --test cad_preview
cargo test --release --locked --lib cad_preview
python -B tools/verify_cad_tiles.py out/bridge-tiles out/bridge-dgn
```

分磚檢查使用 Python 3 和 NumPy，第二個參數可省略，若提供則須為同一原圖的預覽目錄。會檢查色彩、變換、外框、頂點屬性、區域清單及 3DSOLID 封閉性。任何有缺陷的實體皆回傳非零，結果中 `invalid_solid_counts` 會分別列出已知部分還原與宣告完整兩種。普通網格可能是開放表面，另列於 topology。

合成測試含大座標、傾斜平面、負 bulge、弧角跨零、顏色繼承、GLB 位元組、ACIS 邊界、DGN 網格及錯誤輸入。專案圖檔和個案輸出不隨程式簽入。
