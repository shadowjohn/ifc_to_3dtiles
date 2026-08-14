# 淡江大橋物件 Registry 與混合法線 Library 設計

## 目標

在不污染通用 IFC -> 3D Tiles converter 的前提下，為淡江大橋建立可追溯的專案物件管理層。它要能跨甲方多次交付的 IFC / DGN 檔案管理構件，並把已確認的構件行為解析成單次轉檔可用的通用法線規則。

本期預設為 **flat**；指定構件（例如阻泥器、鋼索）改為 **full_smooth**。既有 `smart_smooth_90` 繼續保留，供需要 90 度銳邊保護的全模型診斷輸出使用。

## 邊界與原則

- 通用 converter 不得讀取淡江大橋目錄、DGN 檔名、構件名稱或 SQLite 資料庫。
- 專案 Registry 只保存檔案清單、來源關係、人工確認的物件 family 與規則；不複製約 16 GiB 的甲方原始資料。
- converter 只讀取本次 IFC 已解析的 JSON，產生命中／未命中報表；未命中一律維持 flat。
- 規則不可因名稱相似而默默擴大套用。模糊比對只可列為「待人工確認候選」，不可直接使構件平滑。
- 本期的 library 是「行為重用」：同一類構件以一次設定重複套用平滑策略。幾何 mesh 去重／GPU instancing 是後續獨立效能議題，不是本期承諾。

## 名詞與識別界限

| 欄位 | 用途 | 穩定範圍 | 能否作為 library 主鍵 |
| --- | --- | --- | --- |
| `global_id` | IFC `IfcRoot.GlobalId`，本次轉檔精確選取 | 一個 IFC snapshot 內 | 否；新版本 IFC 可能改變 |
| `dgn_element` | 從來源描述的 `Default:<element>` 萃取 | 一個來源 DGN / model asset 內 | 可，但必須連同 `model_asset` |
| `ifc_step_id` | IFC STEP 實體序號 | 單一 IFC 檔案 | 否 |
| `batch_id` | 3D Tiles tile 內輸出順序 | 單次 conversion run / tile | 否 |
| `model_asset` | 依交付檔名規則識別的邏輯模型，例如 `DJB-M-MB-P130-U10-CO` | 跨交付版本 | 是，搭配 `dgn_element` |

因此，精確套用的暫時鍵是 `(snapshot_id, global_id)`；可跨交付重用的人工 library 鍵是 `(model_asset, dgn_element)`。裸用 `dgn_element` 會碰到不同 DGN 檔都存在同號 element 的情形，不能作為全案唯一鍵。

## 全案資料樹

```mermaid
flowchart TD
  D[delivery：甲方一次交付] --> F[source_file：實體檔案與雜項附件]
  F --> A[model_asset：邏輯模型]
  F --> S[ifc_snapshot：某次 IFC 內容]
  A --> S
  S --> O[ifc_object：本次 IFC 物件]

  P[render_profile：flat / smart_smooth_90 / full_smooth] --> G[object_family：阻泥器、鋼索等]
  A --> M[object_member：asset + dgn element 的已確認成員]
  G --> M
  M --> R[resolved_normal_override：本次 snapshot 已解析 GlobalId]
  O --> R
  P --> R

  S --> C[conversion_run]
  R --> C
  C --> T[tileset_hybrid.json + match report]
```

`source_file` 與 `model_asset` 分離：同名 IFC、壓縮檔、DGN、log 都是可追溯的實體交付；一個邏輯模型可以有多個物理檔和多個版本。BIM 工作執行計畫的正式模型命名以 `DJB-區域1-區域2-部位1-部位2-專業系統` 為骨架；未完整符合的名稱（如輕量 IFC 或監測特例）保留 `naming_status = partial/manual`，不可假裝解析正確。

## 邏輯 table schema（SQLite / MariaDB 相容）

以下為 Registry 的邏輯 schema。資料整理期以 SQLite 的 UUID / text 與 ISO-8601 UTC 實作；網站正式上線後以 MariaDB 承載相同邏輯欄位。schema 不依賴 SQLite rowid 或 SQLite 專有欄位型別。

### 來源與版本

| Table | 主要欄位 | 約束／索引 | 說明 |
| --- | --- | --- | --- |
| `delivery` | `delivery_id PK`, `label`, `received_at`, `root_hint`, `manifest_sha256`, `notes` | `manifest_sha256 UNIQUE` | 甲方一次移交或整理批次 |
| `source_file` | `file_id PK`, `delivery_id FK`, `relative_path`, `file_name`, `extension`, `size_bytes`, `sha256`, `file_role`, `observed_at` | `UNIQUE(delivery_id, relative_path)`；`sha256` index | 僅記錄路徑與指紋，不搬動原檔 |
| `model_asset` | `asset_id PK`, `canonical_name`, `area_1`, `area_2`, `part_1`, `part_2`, `discipline`, `is_integration`, `naming_status`, `name_evidence` | `canonical_name UNIQUE`（僅 `formal`） | 依命名規則歸一的邏輯模型；特例改用人工 canonical name |
| `source_asset_link` | `file_id FK`, `asset_id FK`, `relation`, `confidence`, `confirmed_by` | `PK(file_id, asset_id)` | 同一實體檔可連到 asset，也可標為 package / auxiliary |
| `ifc_snapshot` | `snapshot_id PK`, `file_id FK`, `asset_id FK`, `ifc_schema`, `content_sha256`, `product_count`, `coordinate_ref`, `imported_at` | `content_sha256 UNIQUE`；`asset_id` index | 一個可解析 IFC 的不可變內容版本 |
| `ifc_object` | `object_id PK`, `snapshot_id FK`, `global_id`, `ifc_step_id`, `ifc_type`, `dgn_element`, `name`, `description`, `psets_json`, `style_id`, `trace_json` | `UNIQUE(snapshot_id, global_id)`；`(snapshot_id, dgn_element)` index | 從 IFC metadata 匯入的目前觀察值；`trace_json` 保留描述萃取證據 |

### 行為 library

| Table | 主要欄位 | 約束／索引 | 說明 |
| --- | --- | --- | --- |
| `render_profile` | `profile_id PK`, `code`, `normal_mode`, `angle_degrees`, `position_epsilon`, `description` | `code UNIQUE` | 起始資料為 `flat`、`smart_smooth_90`、`full_smooth` |
| `object_family` | `family_id PK`, `code`, `display_name`, `default_profile_id FK`, `status`, `notes` | `code UNIQUE` | 人員可理解的「阻泥器」「鋼索」等可重用行為群組 |
| `object_member` | `member_id PK`, `family_id FK`, `asset_id FK`, `dgn_element`, `profile_override_id FK NULL`, `status`, `confirmed_by`, `confirmed_at`, `notes` | `UNIQUE(family_id, asset_id, dgn_element)`；`(asset_id, dgn_element)` index | 已確認成員。未指定 override 時繼承 family default profile |
| `family_candidate` | `candidate_id PK`, `family_id FK`, `snapshot_id FK`, `object_id FK`, `candidate_basis`, `score`, `status`, `reviewed_by`, `reviewed_at` | `UNIQUE(family_id, object_id)` | 名稱、Pset、幾何 fingerprint 等輔助比對結果；只能幫人工建 member |

### 轉檔稽核

| Table | 主要欄位 | 約束／索引 | 說明 |
| --- | --- | --- | --- |
| `conversion_run` | `run_id PK`, `snapshot_id FK`, `converter_version`, `input_config_sha256`, `started_at`, `finished_at`, `output_root`, `status` | `(snapshot_id, started_at)` index | 一次 converter 執行與輸出位置 |
| `resolved_normal_override` | `run_id FK`, `object_id FK`, `global_id`, `profile_id FK`, `match_basis`, `status`, `detail_json` | `PK(run_id, object_id)`；`(run_id, status)` index | 專案 Registry 實際解析給本次 run 的規則與審計結果 |

當網站與排程 worker 上線時，稽核層補入下列工作佇列 tables：

| Table | 主要欄位 | 約束／索引 | 說明 |
| --- | --- | --- | --- |
| `conversion_job` | `job_id PK`, `snapshot_id FK`, `requested_by`, `requested_at`, `requested_profile_revision`, `input_config_sha256`, `state`, `attempt_count`, `lease_owner`, `lease_expires_at`, `storage_locator` | `(state, requested_at)`；`(lease_expires_at)` index | 網站建立的可排程工作；一個 job 可因重試產生多次 run |
| `conversion_job_event` | `event_id PK`, `job_id FK`, `occurred_at`, `event_type`, `actor`, `detail_json` | `(job_id, occurred_at)` index | queued／claimed／progress／completed／failed 等不可覆寫歷程 |

`conversion_run` 屆時增加 `job_id FK`、`runner_version`、`exit_code`、`artifact_manifest_sha256`。正式 MariaDB 使用 `CHAR(36)` UUID、`CHAR(64)` SHA-256、`BIGINT` size、`DATETIME(6)` UTC；結構化欄位可先用 `TEXT` 保存 JSON 語意，待有查詢需求時再使用 MariaDB `JSON`。

`object_member` 的 `status` 僅允許 `confirmed`、`disabled`、`retired`；`resolved_normal_override.status` 僅允許 `matched`、`missing`、`ambiguous`、`disabled`。資料庫層應以 foreign key 強制來源完整性，並禁止未確認 candidate 直接輸出為 `matched`。

## 規則解析與優先順序

1. 將每次 IFC 匯入為 `ifc_snapshot` 與 `ifc_object`；`global_id` 在這一步是目前檔案中的精確定位。
2. 從 IFC description 等來源取得可證明的 `model_asset` 與 `dgn_element`。缺任一項時，只保留資料，不自動套 library。
3. 對已確認的 `(model_asset, dgn_element)` 尋找 `object_member`；命中即取 member override，否則取 family default profile。
4. 相同 asset + DGN element 對到零個物件時，寫 `missing`；對到多個物件時，寫 `ambiguous`；兩者皆不可產生 smoothing override。
5. 僅 `matched` 的物件寫進本次的 `resolved_normal_overrides.json`。其餘 feature 保持 flat，並在 match report 讓人員處理。

若確有一次性的例外，可建立僅限該 `snapshot_id + global_id` 的人工 override；它必須標記 `match_basis = snapshot_global_id` 與原因，不能升格為跨版本 library。

## converter contract

專案層輸出的設定檔是通用 JSON，不含 project 路徑、DGN 名稱、asset 名稱或資料庫 ID：

```json
{
  "schema_version": 1,
  "default_profile": "flat",
  "overrides": [
    {
      "global_id": "07jpxN7WL0e9sEdhVfb61n",
      "profile": "full_smooth"
    }
  ]
}
```

converter 驗證 `global_id` 的唯一性、profile 是否為已支援值，以及每筆是否能對應到目前輸入 IFC。它輸出：

- 預設 flat 的既有 tileset；
- 僅在設定檔存在且有有效 override 時，額外輸出 `tileset_hybrid.json`、`tiles_hybrid/` 與單檔 `<name>_hybrid.glb`；
- `normal_override_match_report.json`，列出 `matched`、`missing`、`ambiguous`、`disabled` 與其原因。

hybrid GLB 只對 `full_smooth` feature 使用依位置／180 度的平滑法線；其他 feature 維持 flat。跨 feature 不得混合法線，避免不同物件的接觸面互相污染。viewer 只有在 hybrid artifacts 存在時才顯示第四個「混合」模式；原有三個模式與輸出契約保持相容。

## 初期儲存與正式 MariaDB

資料整理期採 **SQLite 優先、文字檔作交換格式**：

- `project_registry.sqlite` 是單機盤點期的唯一操作來源，提供 foreign key、唯一鍵與交易保護，適合反覆整理甲方原始交付。
- 人工可維護的 `normal_library.seed.json` 可用來首次建立或批次更新 family/member；匯入後由 SQLite 驗證並留存審計資訊。它不是第二個持續寫入的主資料庫。
- 對 converter 一律匯出既定的 `resolved_normal_overrides.json`；可另匯出 JSONL / CSV 報表給 SA 或甲方覆核。converter 不會直接開啟 SQLite。

正式網站上線後，MariaDB 成為唯一操作來源。SQLite 的既有內容以一次性 ETL 搬遷：先凍結 SQLite 寫入、驗證 row count / primary key / foreign key / hash，再以保留 UUID 的同名欄位匯入 MariaDB。搬遷後不讓 SQLite 與 MariaDB 雙向同步，避免兩個主資料來源漂移。

## .NET 10 網站、MariaDB 與排程 Worker

```mermaid
flowchart LR
  U[管理人員] --> W[.NET 10 管理網站與內網 API]
  W <--> DB[(MariaDB Registry / Job Queue)]
  W --> FS[受控檔案儲存：IFC、設定、產物、log]

  TS[Windows Task Scheduler] --> X[.NET Framework 4.8 Runner EXE]
  X -->|claim / heartbeat / complete| W
  X -->|讀取 input / 寫入 artifacts| FS
  X --> C[既有通用 IFC -> 3D Tiles converter]
  C --> FS
```

- .NET 10 網站採 ASP.NET Core 10 的 `WebApplication` host，管理頁面與內網 job API 可同一 host；轉檔流程不在 HTTP request、IIS application pool 或網站 `BackgroundService` 內執行。
- MariaDB 只由 .NET 10 application service 存取。網站 API 擁有 transaction、物件 library、job state 和稽核紀錄；.NET Framework Runner 不持有 MariaDB 帳密，減少跨 runtime 的 driver、schema 與權限耦合。
- Windows Task Scheduler 以受控服務帳號定期啟動 Runner，例如每次啟動只領取一筆工作並結束。是否可同時跑多個 Runner，由 `conversion_job` 的 lease 控制，而非排程器的偶然重疊。
- Runner 透過受限的內網 API 依序 `claim`、`heartbeat`、`complete`／`fail`；它接收已解析的設定檔位置與受控檔案 locator，啟動既有 converter，回傳 exit code、artifact manifest 與 match report 摘要。
- IFC、GLB、3D Tiles 和完整過程 log 不放 MariaDB blob；資料庫只保存 hash、大小、受控 storage locator 和 artifact manifest。網站下載／瀏覽輸出時，由網站依權限產生存取，不直接公開 Runner 工作目錄。

### 工作生命週期

1. 管理人員在網站確認 snapshot、object library 與 normal profile，網站在 MariaDB 建立 `conversion_job(state=queued)`。
2. 排程啟動 .NET Framework 4.8 Runner；Runner 向內網 API claim 一筆尚未被 lease 的 job。
3. API 在交易內將 job 標為 `claimed/running`，寫入 `lease_owner` 和到期時間，並提供本次 immutable config／input locator。
4. Runner 產生 `resolved_normal_overrides.json` 的工作副本、呼叫 converter，並在長時間轉檔中 heartbeat。converter 保持不知道網站、MariaDB 與淡江大橋 library 的存在。
5. Runner 將 exit code、報表 hash 與 artifact manifest 回報 API。成功標為 `completed`，失敗標為 `failed`；逾時 lease 由後續排程回收為可人工重試的狀態，不能默默覆蓋既有 run。
6. 網站以 `conversion_job_event` 和 `conversion_run` 呈現狀態、報表與輸出連結；完整 debug log 仍留在受控檔案儲存。

## 初始資料與維護流程

目前使用者檢視到的 8 個 `global_id` 可先作為本次 `DJB-M-SU-監測` snapshot 的候選／一次性核對清單；其中含有重複 `dgn_element` 的案例時，必須補齊來源 `model_asset` 後才可建 library member。不可把這 8 個 GlobalId 直接當成跨版本永久鍵。

後續每次交付採下列流程：

1. 對交付根目錄做唯讀 inventory，建立 `delivery` 和檔案 hash manifest。
2. 依正式命名規則建立或連結 `model_asset`，特例送人工確認。
3. 匯入 IFC metadata 成為 snapshot／object；產生與既有 library 的 matched、missing、ambiguous 清單。
4. 人員只處理差異：確認 candidate、停用失效 member，或建立新的 family member。
5. 網站產生本次 immutable JSON 與 `conversion_job`；排程 Runner 執行 converter，將 match report 與 artifact manifest 回寫 MariaDB，供下次交付比對。

這讓「同一類阻泥器／鋼索」的行為不必每次從零設定；但新的 asset、DGN element 或不確定的匹配仍須人工確認一次。

## 非目標

- 不在本期建立完整的淡江大橋專案管理 UI、檔案搬移器或 DGN 幾何解析器。
- 不以 IFC `ifc_step_id`、tile `batch_id` 或裸 `dgn_element` 管理跨版本構件。
- 不以模糊名稱／同色／相近幾何自動套用 `full_smooth`。
- 不改動 IFC 幾何、材質、樓層／屬性模型，亦不在 core 增加任何淡江大橋特判。
- 不承諾本期做 glTF mesh 去重或 GPU instancing。
- 不在 .NET 10 HTTP request 或 IIS application pool 內直接執行長時間 IFC 轉檔；也不讓 .NET Framework Runner 直接持有 MariaDB 操作權限。

## 驗收條件

- 任一 converter input 都能在沒有專案 Registry 的情況下維持既有 flat／90 度／全平滑行為。
- 專案層可由 `(model_asset, dgn_element)` 產生僅含本次 `global_id` 的通用 override JSON。
- 未命中、歧義、或缺少 asset/DGN evidence 的物件不會被平滑，且會在報表中可見。
- 指定阻泥器的圓形區域在 hybrid 輸出呈現 full_smooth，未指定構件仍為 flat。
- 新 IFC snapshot 的 GlobalId 漂移不會覆寫舊紀錄；只會產生可審核的新 mapping 結果。
- 原始交付檔可由 delivery manifest、hash、相對路徑與 asset/snapshot 關係回溯。
- 資料整理期可只部署 SQLite 和 JSON/JSONL 匯出；網站上線後由 MariaDB 取代 SQLite 並保持 converter JSON contract。
- 任一排程 Runner 重疊、崩潰或逾時時，同一 conversion job 不會被兩個 worker 同時有效執行，且網站可看到可追溯的 job event 與 run 結果。
