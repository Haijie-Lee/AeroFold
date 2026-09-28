# UR-01 服务端 GET /history plan（caliber ML · ui-real-core 单元 1/4）

> program=.campaign/program/ui-real-core.yaml；分支=2026-09-28-ur-01-history-api；基线 main=41071f2。

## §1 对齐快照（选材实证）

1. **契约 §3.8 仅一行**（`GET /history`，cursor/limit 分页，无响应 schema）；服务端零实现（router/store 全 grep 无命中）；前端零接线（UR-02 消费）。
2. **sessions 表完备**（migrations/0002_sessions.sql）：session_id/state(13 态闭集)/path_type/key_type/total_bytes/transferred_bytes/created_at/accepted_at/ended_at/sender_device_id/receiver_device_id 全在——纯 SELECT 投影，零迁移。
3. **三判例**：keyset 分页=allowlist（cursor/limit 查询参数、limit 缺省 50 上限 200 钳制在 Service.List 单一出处、返回 entries+nextCursor）；当事方谓词=files/service.go:152 `$2 IN (s.sender_device_id, s.receiver_device_id)`；投影列单源=session/service.go recCols 常量。
4. **路由**：auth.Middleware 之下挂载（allowlist 判例 :214-218）；authedDeviceID 取主体。
5. **time 序**：created_at DESC（最近在前）；keyset cursor=.created_at+.session_id 复合（同刻多行稳定性）。

## §2 GC

- G3：device_id 全程 %.8s 不适用（服务端内部日志已有纪律照旧）；响应不含密钥材料。
- G4/G6 显式路径 add；coder 不 push；Go cwd=server/、GOCACHE=.gotmp/.gocache。
- 零命中假绿防线：integration 测试跑真 PG（docker compose pg），判定解析 `--- PASS` 计数。

## §3 Review Focus

- 当事方谓词严格性：只能查到「我是 sender 或 receiver」的行——禁全表；peer_device_id 出口不泄露第三方。
- cursor 无效串（非 base64/畸形 JSON）→ 400 VALIDATION_FAILED（allowlist 判例对齐——先核其 Cursor 解析错误面再逐字）。
- state 出口=13 态闭集原样；不新增状态映射层。
- 契约修订=REVISION/MINOR（响应 schema 首次入契，非破坏变更）。

## §4 契约矩阵（响应 schema 定案→回写契约）

`GET /api/v1/history?cursor=<opaque>&limit=<1..200>`，Bearer 设备 token：
`200 {"items":[{session_id, role:"sender"|"receiver", peer_device_id, key_type, state, path_type:null|五值, total_bytes, transferred_bytes, created_at, accepted_at:null, ended_at:null}], "next_cursor":null|"..."}`；items 按 created_at DESC, session_id DESC；无更多=next_cursor:null。错误：401 未鉴权；400 cursor 畸形/limit 非整数（allowlist 同面）。

## §5 任务序列

- **T1（coder，server 面）**：新包 `internal/history`（Service+List：keyset 查询+钳制+谓词 `$2 IN (sender,receiver)`）；`internal/httpapi/history.go` handler（authedDeviceID+参数解析对齐 allowlist）+ router 注册（auth 组内 `/api/v1/history` GET）+ deps 接线（router.go History *history.Service）；integration 测试 `history_integration_test.go`（真 PG：双设备三会话多态数据→sender 视角仅见己方/ receiver 视角/分页游标回翻/limit 钳制/cursor 畸形 400）。`go vet ./... && go test ./internal/history/ ./internal/httpapi/ -count=1` + integration tag 全绿。commit。
- **T2（编排者）**：契约 §3.8 补响应 schema 行+REVISION 尾行（v1.5 MINOR，2026-09-28）；result 五行→collect→gate→push+merge。
- 证据：raw/ 下 integration 输出+新端点 curl 冒烟（ECS 部署态可延至 UR-04 真链冒烟——本单元本地 integration 为准，ECS 部署随 UR-02 前置部署批）。

## §6 验证总纲

1. T1 全绿含 integration（`--- PASS` 计数≥5）；vet 零告警。
2. 契约 diff=恰 §3.8 schema+尾行（禁触他节）。
3. gate：CI server-ci 绿（server/** 触发）。

## §7 风险

- keyset cursor 与 allowlist 实现不同构（时间+id 复合 vs 纯 id）→ T1 先读 allowlist.List 全文再动手；若其 cursor 已是复合形态直接逐字同构。
- ended_at NULL 行排序（进行中会话混入）→ 不滤态（历史=全态列表，UI 自行徽章化）；cursor 含 NULL 面用 created_at 非 NULL 保证（NOT NULL 列）。
- integration 环境无 PG（本地）→ 既有 integration 判例同门（docker compose 或 CI）；本地无则 CI 跑+如实记录。

## §8 skill 映射

T1=caliber:coder；彩排=caliber:plan-reviewer；独立审查=caliber:code-reviewer；T2=编排者。

## §9 勘误表

- 空（选材实证：契约行/表结构/三判例/路由形态五面）。
