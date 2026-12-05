# UniCou Proctor — 依專案實際狀況修訂的開發設計

> 依據：UniCou monorepo（`api/` Hono+D1+DO、`app/` Flutter 含 Web、`docs/`）於 2026-12-05 的實際內容。
> 原構想（網頁喚醒 Rust Agent 接管瀏覽器）方向保留，以下是與現況對不上、需要調整的地方。

## 1. 現況盤點

| 項目 | 現況 | 對 Proctor 的影響 |
| --- | --- | --- |
| Proctor repo | 空的（只有 `.gitattributes`，無 commit） | 從零開始 |
| 計分考卷 | 已完成：考卷是 `activities.kind='exam'`；`/activities/{aid}/open`、`/submission`（整份交卷、Idempotency）、批改、統計 | Proctor 不重做考卷，只負責「環境」與「事件回報」 |
| 作答監控 | 只在規格：T-EXAM-09／S-EXAM-03（v2）、`monitor_events` 表、`monitor.event {blur\|focus}`；**D-07：離開 >5 秒記為可疑，僅記錄、不自動處置** | Proctor 事件應併入同一套 `monitor_events`，不另起爐灶 |
| Proctor 相關 API | **沒有**：無 launch token、無心跳、無座位、無解鎖（`heartbeat` 只出現在 CourseLive DO 的連線保活） | 必須先定後端合約（見 §3） |
| 前端 | Flutter（Web 與 `/` 同源），登入走 Bearer；沒有「考場模式」路由 | Kiosk 載入的是 Flutter Web，需加考場模式入口 |
| 本機環境 | macOS arm64，**未安裝 Rust（無 cargo/rustc）** | 無法在此編譯 Windows 目標；需先裝工具鏈或靠 CI |

## 2. 與原構想的差異（建議）

1. **用 WebView2 內嵌，不啟動 Edge/Chrome Kiosk。** 用 `wry`/`webview2-com` 開自己的無邊框視窗：天生沒有擴充功能、沒有網址列、可直接掌握視窗焦點、可注入 token，不必處理 `--user-data-dir` 清理與使用者 Edge 原則。（備案：Edge `--kiosk --inprivate --disable-extensions`。）
2. **心跳熔斷與 D-07 衝突。** 原構想「斷線即鎖卷、須老師解鎖」是自動處置；現有決策是「只記錄」。需要使用者決定：Proctor 考試是否為獨立政策（建議：考卷設定 `proctor: required` 時才啟用鎖定，一般考卷維持 D-07）。
3. **座位表不存在。** 後端沒有教室／座位模型；先以「電腦名稱」原樣回報、老師端顯示，座位對應列後續。
4. **自簽憑證不能消除 SmartScreen。** SmartScreen 看的是下載來源的 Mark-of-the-Web；母片預裝的檔案本來就沒有 MOTW。自簽憑證的真正用途是搭配 AppLocker/WDAC 白名單與完整性檢查，文件不應宣稱它「消除警告」。
5. **使用者模式擋不住一切。** Ctrl+Alt+Del、部分 Win 組合鍵無法完全攔截；做法是低階鍵盤 hook + 失焦偵測 + 事件記錄，而非承諾「鎖死」。需在文件寫清楚能力邊界。
6. **隱私。** 程序掃描只回報「命中的黑名單程序名稱」，不上傳完整程序清單；不截圖、不錄音。

## 3. 後端合約（需在 UniCou `api/` 新增，migration 0003）

- `proctor_sessions`（activity_id, user_id, machine_name, launch_token_hash, used_at, last_heartbeat_at, locked, unlock_by）
- `monitor_events` 沿用規格表，`kind` 擴充：`blur|focus|multi_monitor|vm|blocked_process|heartbeat_lost|tamper`
- 端點：
  - `POST /activities/{aid}/proctor/launch`（學生）→ 一次性 token + `unicou-proctor://start?token=…&api=…`
  - `POST /proctor/exchange`（Agent，token 一次有效、短效）→ 綁定機器的 session credential
  - `POST /proctor/preflight`（Agent，回報環境檢查結果；失敗則不放行作答）
  - `POST /proctor/heartbeat`（每 3 秒；DO 或 KV 記時間，**不喚醒 CourseLive**，延續 SDD §10.8）
  - `GET /activities/{aid}/proctor/sessions`、`POST …/{sid}/unlock`（STAFF）
  - 考卷 `open`／`submission` 在 `proctor: required` 時要求有效 proctor session

## 4. Rust Agent 結構

```
unicou-proctor/
  crates/
    proto/      # 純邏輯、跨平台可測：deep link 解析、設定、事件模型、黑名單比對、心跳狀態機
    agent/      # Windows 實作（cfg(windows)）：註冊協定、WebView2 視窗、hook、程序/螢幕/VM 偵測
  installer/    # 寫入 HKCR\unicou-proctor 的安裝腳本（MSI 或 WiX）
```

純邏輯放 `proto`，使它能在 macOS 上 `cargo test`；Windows 專屬呼叫隔在 `agent`，用 CI（windows-latest）編譯。

## 5. 里程碑

- **P0 後端合約**（api migration + 路由 + 測試）—— 不寫就無法整合
- **P1 `proto` crate** + 單元測試（可在任何平台跑）
- **P2 `agent` 啟動流程**：協定喚醒 → exchange → preflight → WebView2 視窗
- **P3 監控**：鍵盤 hook、焦點、白名單軟體、心跳與事件回報
- **P4 安裝包 + CI（windows-latest）+ Flutter 考場模式入口 + 老師端監控頁**
