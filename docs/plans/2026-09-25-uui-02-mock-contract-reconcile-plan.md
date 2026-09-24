# U-UI-02 Mock 服务端与契约对账门 — 实现 plan（ML 级）

> 程序：aerofold-ui ｜ 单元：U-UI-02 ｜ brief：`.campaign/program/U-UI-02-brief.md`
> 执行者逐字执行本文件；值均带出处（实测 2026-09-25 或文件引用）。契约权威 = `docs/api/contract-v1.md`（只读；漂移只写 `docs/api/DRIFT-LOG.md`）。

## 对齐快照

- **目标重推**：`client-mock/` Go Mock 服务端实现**发送端所需 REST/WS 子集**（对 `docs/api/contract-v1.md` v1.0 快照），供 U-UI-03 拖拽/进度/降级确认全链路与演示使用；门 = Mock 端点表 vs 契约端点表**行级对账输出**（`.campaign/evidence/ui/u02-mock-contract-reconcile.md`），可复跑。
- **道层条款**：不写 `server/`、`crates/`、`wire/` 与根文件；契约文件只读；CONVENTIONS.md 只读（零新增 Go 依赖 G2、表驱动测试、`go test -race ./...` 全绿 G7 照守）；每任务恰一 commit、显式路径、禁 `git add -A`（G8）。失败形状 = Mock 与契约漂移失控 / 假绿测试。
- **方案选定记录**：Go 1.27.1（实测 2026-09-25，与 server/go.mod `go 1.27.1` 一致）；WS 库复用 `github.com/coder/websocket v1.8.15`（server/go.mod 既有钉版，零新增依赖 = 不引入仓库外新库；裁定：手写 RFC6455 属新增未审协议代码，劣于复用）；路由 = 标准库 `net/http` ServeMux 方法路由（Go 1.22+，不引 chi）；Ed25519 = `crypto/ed25519` 标准库。
- **挂起项**：①真 JWT（EdDSA）票据——mock 用不透明 token（客户端视角兼容），汇合时 U-M2-08 对账；触发器 = 汇合集成。②在途扩展段（§3.6/§4.2【在途扩展】）按 v1.0 快照原样实现——M2 线收账后契约更新时再消化。
- **前提清单**：①契约文件在 `docs/api/contract-v1.md`（origin/main 已吸收，本轮 worktree 已 rebase）②`client-mock/` 不存在（全新）③U-UI-01 已交付 `client/`（gate 的 lint_cmd 依赖它，仍有效）④`wire/vectors/closecodes.json` 存在（9 条目，字段 code/name/hex，实测 2026-09-25）⑤`docs/api/DRIFT-LOG.md` 存在（主线步 1 建的初始文件，随 origin/main 吸收在案）。

## Global Constraints

1. 写入面 = `client-mock/` + `docs/api/DRIFT-LOG.md`（append-only，本单元恰 1 条新条目，见 T5）+ `.campaign/evidence/ui/`；其余不碰（契约文件只读！）。
2. 依赖白名单：`github.com/coder/websocket v1.8.15`（唯一非标准库依赖，与 server/go.mod 同版）+ Go 标准库；**禁新增任何其他 require**。
3. 协议字面值单一权威：WS close code 禁造表外值——mock 只会发 `1000`（正常）与 `4401`（WS 鉴权失败，契约 §4.1）；`4000-4008` 为中继数据面保留段，mock 不使用，其知识以 `wire/vectors/closecodes.json` 为准（T4 向量吃用测试）。
4. 测试纪律（CONVENTIONS + learnings 2026-09-24-relay-integration-false-greens）：表驱动用例具名；真栈测试（httptest 真服务器 + 真 WS 连接，禁 fake conn）；并发入口有真并发用例；`cd client-mock && go test -race ./...` 全绿是门槛。
5. 错误信封逐字守契约 §2.1 四字段：`{error, message, details, request_id}`；错误码 = §2.2 全表 16 项，HTTP 状态映射逐行一致。
6. 执行通则（同 U-UI-01 plan §Global 7-9）：commit = 显式 add + `git commit -m "<message>"`；断言命令在仓库根或 `client-mock/`（步骤显式给 cd）；父目录随建；禁则层与操作层冲突停步上报。

## Review Focus（≤5）

1. **对账覆盖完整性**：契约每行必须出现在对账输出（IMPL / EXCLUDED+理由 / FAIL）——parser 计数断言钉死 REST=30、WS=31（见契约矩阵），防止 parser 漏行造成假绿对账。验证锚 = T5-A2。
2. **契约只读**：任何任务不得改 `docs/api/contract-v1.md`。验证锚 = T5-A5（git diff 该文件为空）。
3. **WS 鉴权真栈**：4401 必须真连接实测（真 WS 客户端读 close 帧），禁单测 mock。验证锚 = T4-A1。
4. **Idempotency 强制面**：/pair、/sessions/{id}/candidates 必须支持且重放同响应（mock 不实现 /diag/checks，见 EXCLUDED）。验证锚 = T2-A3。
5. **并发广播真并发**：WS hub 多客户端 fan-out 用真并发测试（learnings 三：串行化屏蔽竞态）。验证锚 = T4-A3。

## 契约矩阵

| 契约项 | 值（逐字） | 消费 | 产出 |
|---|---|---|---|
| 模块 | `github.com/Haijie-Lee/AeroFold/client-mock`，`go 1.27.1`，唯一 require `github.com/coder/websocket v1.8.15` | 全部 | T1 |
| 监听 | env `MOCK_ADDR` 缺省 `127.0.0.1:8091`（未测占用；首跑验证，冲突则换 8092 并记 ruling） | T1 | T1 |
| 契约文件相对路径 | 自 `client-mock/internal/reconcile/` 包目录 = `../../../docs/api/contract-v1.md` | T5 | T5 |
| 契约行数基准 | REST 端点行 = **30**（§3.1–3.9 表，2026-09-25 逐表实数 1+3+4+3+2+9+4+1+3）；WS 事件行 = **31**（§4.2 表实数；prose 称 30 = 契约内部不一致，T5 落 DRIFT-LOG） | T5 | T5 |
| IMPL/EXCLUDED 划分 | REST：IMPL 14（health、devices×3、pair×2、sessions×8）/ EXCLUDED 16（receive/keys×4、allowlist×3、stun×1、tus×4、history×1、diag×3）。WS：IMPL 21 / EXCLUDED 10（pair.request、transfer.incoming、diag.*×6、key.*×2）。逐行清单与理由在 T5 registry.go | T3,T5 | T5 |
| 设备/密钥 mock 值 | 接收端固定设备 `dev-receiver-01`（platform `windows`，name `MockReceiver`）；有效临时密钥恰一 `AF7K-2M9Q`；有效固定密钥恰一 `AF-2M9QX8VHKND4TQEC7RJ1PW5`；其余密钥一律 `KEY_INVALID` 403 | T1,T2 | T1 |
| 会话 ID | `sess-` + 8 位小写 hex（crypto/rand） | T3 | T3 |
| 错误码映射 | §2.2 全 16 行逐行进 `errors.go` 表（码/HTTP/语义），RECEIVER_OFFLINE 附 `last_seen_at`，RATE_LIMITED 附 `retry_after_seconds`（mock 恒 60） | T1 | T1 |
| token | register 返回 `{device_id, server_nonce, token:"mocktok-"+16hex}`；token 永不过期（无 JWT/无过期逻辑，对齐快照挂起①）；后续 Bearer 校验 | T1 | T1 |
| device_id | 动态注册 = `dev-` + 12 位小写 hex；接收端固定 `dev-receiver-01` | T1 | T1 |
| 鉴权豁免面 | 免 Bearer = `GET /api/v1/health`、`POST /api/v1/devices/register`、`GET /api/v1/ws`（WS 走首帧 device.auth）、`/__mock/*` 全部（mock 控制面，dev 工具） | T1,T4 | T1 |
| devices 读面 | `GET /devices/me` → `{device_id, platform, name, online:true, last_seen_at:<now RFC3339Z>}`；presence 未知 device_id → 200 `{device_id:<原样回显>, online:false, last_seen_at:null}`（mock 简化，入对账注记） | T1 | T1 |
| details 落点 | RECEIVER_OFFLINE → `details.last_seen_at`；RATE_LIMITED → `details.retry_after_seconds`（恒 60）；VALIDATION_FAILED → `details.fields` 数组 | T1 | T1 |
| WS 握手 | `GET /api/v1/ws` 升级；首帧 5s 内 `{"type":"device.auth","payload":{"device_id","sig"<base64 Ed25519 签 server_nonce>}}`；验证失败或超时 → Close 4401；成功回 `{"type":"device.authed","seq":1,...}` | T4 | T4 |
| WS 信封 | `{type, seq, ts, payload}`；seq 每连接自 1 单调递增；心跳 15s（mock 不主动断 45s 静默客户端——dev 工具简化，记对账注记） | T4 | T4 |
| 场景驱动（MOCK-ONLY） | `POST /__mock/receiver/online` `{"online":bool}`；`POST /__mock/scenario` `{"name":"happy"\|"degraded"\|"resume"\|"reject"\|"timeout","session_id"?}`（session_id 省略 = **最新创建的会话**，store 按创建时间序）；`POST /__mock/consent` `{"session_id","decision":"continue"\|"cancel"\|"strict"}`（U-UI-03 降级确认 UI 的 dev 接缝）；`GET /__mock/state` → 全量内存态 JSON dump（结构自便，测试只用 HTTP 200 判定） | T4 | T4 |
| 场景语义 | happy：pair.accepted→connect.progress→connect.established(lan)→transfer.progress 每 500ms `{session_id, bytes_sent 递增, total_bytes:104857600}`→bytes 到顶→transfer.completed。degraded：→fallback.verifying→fallback.verdict{verdict:"below_floor", measured_mbps:3.2, relay_region:"cn-east-1"}→awaiting_consent；/​__mock/consent continue→transferring（path_type=relay）→completed；cancel→rejected；strict→connect.failed{reason:"strict_mode_blocked"}→failed。resume：transfer.paused{reason:"peer_offline"}→2s 后 WS 推 `resume.state` 事件帧（模拟接收端上报经 C 转发）→恢复 transferring→completed。reject/timeout：pair.rejected{reason}/pair.timeout | T4 | T4 |
| WS幀补充 | device.authed 成功回帧逐字 = `{"type":"device.authed","seq":1,"ts":<RFC3339Z>,"payload":{"device_id":"<id>"}}`；心跳不实现（dev 简化，入对账注记）；transfer.progress/暂停恢复类事件只发给「与会话关联的 sender 连接」+ 广播型事件（device.presence）发全部连接 | T4 | T4 |

## 任务块

### T0（编排者已完成）：分支 `2026-09-25-u-ui-02-mock-contract-reconcile`。执行者核对 `git branch --show-current`。

### T1 模块脚手架 + 错误信封 + 设备族

画像: 性质=新增; 难度=集成; 领域词=[go,http,ws-mock]

步骤：创建 `client-mock/`：`go.mod`（module/go/require 三段逐字如契约矩阵）、`main.go`（装配 mux、`MOCK_ADDR` listen、stdout 打一行 `mock listening on <addr>`）、`internal/api/errors.go`（§2.2 全 16 行表 + `writeErr(w,r,code,details)` 写 §2.1 信封，request_id = 12hex crypto/rand）、`internal/api/server.go`（ServeMux：`GET /api/v1/health` 免鉴权 → `{"version":"mock-1.0.0","time":<RFC3339Z>,"capabilities":["pair","fixed_key","temp_key"]}`；鉴权中间件拦 Bearer，仅放行 health 与 `POST /api/v1/devices/register`；无效 token → 401 `DEVICE_AUTH_FAILED`）、`internal/api/devices.go`（register：接收 `{public_key(ed25519 base64), platform, name}` 存表 → `{device_id, server_nonce(32hex), token}`；`GET /api/v1/devices/me`；`GET /api/v1/devices/{id}/presence` → `{device_id, online, last_seen_at}`，接收端初始 offline，last_seen_at = 固定 `2026-09-25T00:00:00Z`）、`internal/store/memory.go`（devices/sessions/idempotency 内存表 + mutex）。

验证：
- T1-A1：`cd client-mock && go build ./... && go vet ./...` → 两命令退出码均 0。**本任务不跑 `go mod tidy`**——T1 无代码 import coder/websocket，tidy 会剪掉 require 与矩阵冲突；tidy 移至 T4 步骤 0（届时 import 已存在）。
- T1-A2：`cd client-mock && go test ./...` → exit 0（本任务附 `errors_test.go`：表驱动 16 错误码 → HTTP 码映射逐行断言 + 信封四字段逐字断言）。
- T1-A3：真栈冒烟（`server_test.go` 用 httptest.NewServer）：register（合法 ed25519 公钥 base64，测试内生成）→ 200 含 `device_id/server_nonce/token`；无 token 调 `/api/v1/devices/me` → 401 `DEVICE_AUTH_FAILED`；health 免鉴权 200。
- commit：`git add client-mock`；message `feat(m2mock): U-UI-02 T1 mock 骨架+错误信封+设备族（chi 不用，stdlib mux）`。

### T2 配对族（含竞态拦截与幂等）

画像: 性质=新增; 难度=集成; 领域词=[go,pair,idempotency]

步骤：`internal/api/pair.go`——`POST /api/v1/pair/prepare`：`{"key":"..."}` → 命中密钥表（契约矩阵两把）→ `{"receiver":{device_id,name,platform},"online":<bool>,"need_confirm":<temp?true:false>}`；不命中 → 403 `KEY_INVALID`。`POST /api/v1/pair`：`Idempotency-Key` 头必带（缺失 → 400 `VALIDATION_FAILED`，details.fields=["Idempotency-Key"]）；体 `{"key","files":[{"rel_path","size"}],"path_preference"?,"strict_direct"?,"ipv6_enabled"?}`；校验密钥；接收端 offline → 409 `RECEIVER_OFFLINE` + details.last_seen_at（**竞态拦截语义**：prepare 通过后仍复检）；固定密钥命中 → `{"session_id"}`（accepted 直建）；临时密钥 → `{"session_id","state":"pending","expires_at":<now+120s RFC3339Z>,"confirm_timeout_seconds":120}`——**两形态字段并给**（契约 §3.5 为「或」关系，§0 客户端兼容原则允许字段超集；下游 consent/GET 均需 session_id）。**幂等缓存只存 2xx 响应**（4xx/5xx 不入缓存，重试语义）；缓存 24h（内存 map，key=Idempotency-Key+device_id）→ 重放返回**首次响应逐字节**。临时密钥 pair 无任何 WS 外发（无接收端客户端）；pending 会话由场景驱动经 /__mock 推进。

验证：
- T2-A1：表驱动 `pair_test.go`：AF7K-2M9Q prepare → need_confirm=true；AF-2M9QX8VHKND4TQEC7RJ1PW5 → need_confirm=false；`AF-BAD` → 403 KEY_INVALID。
- T2-A2：接收端 offline 时 pair → 409 RECEIVER_OFFLINE 且 details.last_seen_at 非空；`POST /__mock` 不可用前用 store 直切 online 态（T4 后补一条走 /__mock 的复验）。
- T2-A3：同 Idempotency-Key 两次 POST /pair → 两响应体逐字节相等且 session_id 相同；不同 key → 不同 session。
- commit：`git add client-mock`；message `feat(m2mock): U-UI-02 T2 配对族（竞态拦截+Idempotency 重放）`。

### T3 会话族（8 端点 + 内存状态机）

画像: 性质=新增; 难度=集成; 领域词=[go,session,state-machine]

步骤：`internal/api/sessions.go` + 状态机（store 内）：状态集 = pending/accepted/connecting/relay_verifying/awaiting_consent/transferring/paused/completed/rejected/failed/expired/abandoned（全集出处 = `docs/designs/web-ui/state-data-contract.md` §1）。8 端点逐字钉死：GET `/api/v1/sessions/{id}` → `{session_id,state,progress:{bytes_sent,total_bytes},path_type?,updated_at}`（不存在/不属本设备 → 404 `SESSION_NOT_FOUND`）；`POST /api/v1/sessions/{id}/accept` 空 body → 204（pending→accepted，非 pending → 409 `SESSION_STATE_CONFLICT`）；`POST /api/v1/sessions/{id}/reject` `{"reason"}` → 204（同冲突规则）；`POST /api/v1/sessions/{id}/candidates` `{"candidates":[{type,ip,port,priority}]}`（type 枚举 = `lan|ipv4_srflx|ipv6|relay`；`ipv6_enabled=false`（会话创建时记录）且项的 ip 含 `:`（即 ipv6 项）→ 400 `VALIDATION_FAILED`，C6 语义；Idempotency-Key 必带）→ 204；`GET /api/v1/sessions/{id}/candidates` → 列表；`POST /api/v1/sessions/{id}/path` `{"path_type","measured_mbps","rtt_ms"}`（measured_mbps<0 或 ≥10^6 → 400 `VALIDATION_FAILED`，KI-015 上界意识；**纯存储不驱动状态机**）→ 204；`POST /api/v1/sessions/{id}/resume-state` `{"file_id","contiguous_offset","bitmap_ranges","verified_ok"}` → 204；`POST /api/v1/sessions/{id}/files` `{"files":[{rel_path,size,hash}]}` → 204。测试内受保护端点调用前置 = 先 register 取 token（`registerDevice(t)` helper），全 plan 测试同此 helper。

验证：
- T3-A1：`sessions_test.go` 表驱动：全 8 端点正例各一；reject 后再 accept → 409 SESSION_STATE_CONFLICT；未知 session → 404；candidates 含 ipv6 而 ipv6_enabled=false → 400；measured_mbps=1000000 → 400。
- T3-A2：`go test ./...` 全绿。
- commit：`git add client-mock`；message `feat(m2mock): U-UI-02 T3 会话族+内存状态机（C6/KI-015 负例）`。

### T4 WS hub + 场景驱动 + 向量吃用

画像: 性质=新增; 难度=判断; 领域词=[go,websocket,concurrency,ws-hub]

步骤：**步骤 0：`cd client-mock && go mod tidy`**（ws.go 将 import coder/websocket，require 保留并生成 go.sum）。`internal/api/ws.go`——`GET /api/v1/ws`（免 Bearer；鉴权走首帧）：升级（coder/websocket）→ 5s 内读首帧 device.auth（Ed25519 验签 server_nonce，`crypto/ed25519`）→ 败/超时 `Close(4401, "device auth failed")`；成功 → 注册连接、回 device.authed（逐字形态见矩阵「WS幀补充」），此后每发一帧 seq 自增；hub 广播（广播型 device.presence 发全部连接；会话型事件只发关联 sender 连接）。`internal/api/scenario.go`——`/__mock/` 四端点（免鉴权；契约矩阵逐字）+ 场景 goroutine（语义见矩阵「场景语义」行）。向量吃用：`internal/api/vectors_test.go` 读 `../../../wire/vectors/closecodes.json`（JSON 数组，条目字段 code/name/hex，9 条目实测 2026-09-25）断言：①9 条目 code/name 与 mock 内「中继保留段」表逐字一致（mock 不外发 4000-4008）；②mock 可发值集常量恰为 {1000, 4401}（集合相等断言）。

验证（真栈 + 真并发，learnings 三纪律）：
- T4-A1：真 WS 客户端（coder/websocket dial httptest 服务器）连后发非法签 → 读到 Close 帧 code=4401。
- T4-A2：合法握手（测试内生成 ed25519 密钥对 + 先 register）→ 收到 device.authed；`POST /__mock/receiver/online {"online":true}` 后 ≤2s 内收到 `device.presence{online:true}` 帧。
- T4-A3：真并发——每轮：3 客户端各自 register+pair（临时密钥、**各用唯一 Idempotency-Key**）建 pending 会话 → 起跑屏障 → 3 客户端同时握手 authed → `POST /__mock/scenario {"name":"happy","session_id":<各自>}` → 3 连接均各自收到 seq 严格递增的 transfer.progress ≥3 帧。共 10 轮（learnings 二：单轮无证据力）；整测用 go test 默认超时（10m，实测每轮约 8s，总量富余）。
- T4-A4：degraded 场景 → 客户端收到 fallback.verdict{verdict:"below_floor"}；POST /__mock/consent continue → 会话转 transferring（GET sessions 断言）。
- T4-A5：`cd client-mock && go test -race ./...` → exit 0。
- commit：`git add client-mock`；message `feat(m2mock): U-UI-02 T4 WS hub+场景驱动（4401 真栈+真并发×10）`。

### T5 契约对账门 + DRIFT-LOG + 全绿收口

画像: 性质=新增; 难度=判断; 领域词=[go,reconcile,markdown-parse]

步骤：`internal/reconcile/registry.go`——mock 端点/事件注册表：REST 14 IMPL（逐行列方法+路径）+ 16 EXCLUDED（逐行理由：receive/keys×4=「接收端域，发送端 UI 不消费」；allowlist×3=「接收端域」；GET /stun/credentials=「引擎面（可选），UI 不消费」；tus×4=「引擎数据面（降级传输），UI 只消费降级确认态」；GET /history=「MVP 三屏无历史视图」；diag×3=「体检 REST 入口，发送屏 MVP 消费 WS 事件面」）；WS 21 IMPL + 10 EXCLUDED（pair.request/transfer.incoming=「C→R 接收端推送，mock 无接收端客户端」；diag.*×6=「体检族」；key.*×2=「接收端密钥域」）；MOCK-ONLY 清单（/__mock/×4 + device.auth 机制）。`internal/reconcile/contract_parse.go`——解析 `../../../docs/api/contract-v1.md`（**测试内相对路径一律先向上找 go.mod 锚定 module 根**，再从 module 根拼相对路径——`go test` 的进程 CWD 是包目录，env 里的相对路径同样先按此规则锚定后再使用）：REST 行 = 首格属方法白名单 {GET,POST,PUT,DELETE,PATCH,HEAD} 且次格以 `/` 开头的双反引号表行；WS 行 = §4.2 节内首格反引号、含 `.` 的小写事件名行；**行数断言内置：REST=30、WS=31，不符即测试 FAIL**（防 parser 漏行假绿）。`internal/reconcile/reconcile_test.go`——TestContractReconcile：每条契约行归桶 IMPL/EXCLUDED/MISSING（MISSING>0 → t.Fatal）；env `MOCK_RECONCILE_OUT` 非空时写 markdown 报告（结构：①行级对账表 REST 30 行，行形 `| \`METHOD\` | \`/path\` | IMPL 或 EXCLUDED(理由) |` ②WS 31 行，行形 `| \`event\` | IMPL 或 EXCLUDED(理由) |` ③MOCK-ONLY 清单 ④mock 简化注记：不透明 token 永不过期（无 JWT）、心跳 15s/45s 不执法、未知设备 presence 回 offline ⑤契约内部一致性备注：§4.2 prose「30 事件」vs 表 31 行 ⑥复跑命令行）。DRIFT-LOG：向 `docs/api/DRIFT-LOG.md` **append 恰一行**：`| 2026-09-25 | UI（U-UI-02 对账门） | contract-v1.md §4.2 | 叙述称「全量 30 事件」但事件表实列 31 行（多出 key.rotated 或叙述漏计）；以表格为准，mock 按 31 行对账 | open |`——append 前读现文件核对：文件存在且表头列数 = 该行列数（6 列）才执行；**文件缺席或列结构不符 → 停步上报，禁自建表头、禁改既有行**。证据件（reconcile md、运行日志）不入 git（`.campaign/` 已 gitignore），由 gate 检查存在性。

验证（每条独立命令，均在仓库根执行；子壳 `(cd ...)` 的 cd 不外泄）：
- T5-A1：`cd client-mock && go test -race ./...` → exit 0（G7 门槛全量）；随后 `cd ..` 回根。
- T5-A2：`(cd client-mock && MOCK_RECONCILE_OUT=../.campaign/evidence/ui/u02-mock-contract-reconcile.md go test ./internal/reconcile -run TestContractReconcile -v)` → exit 0（测试内部把该相对路径锚定到 module 根后写盘，实际落点 = 仓库根 `.campaign/evidence/ui/u02-mock-contract-reconcile.md`）；随后在仓库根 `test -s .campaign/evidence/ui/u02-mock-contract-reconcile.md && echo RECONCILE-OK` → 输出 `RECONCILE-OK`。
- T5-A3：`grep -c "^| \`" .campaign/evidence/ui/u02-mock-contract-reconcile.md` → ≥61（REST 30 + WS 31 行级条目全在）。
- T5-A4：`grep -c "MISSING" .campaign/evidence/ui/u02-mock-contract-reconcile.md` → 输出 `0`（注意 grep 计 0 时退出码为 1，按 stdout 判定）。
- T5-A5：`tail -1 docs/api/DRIFT-LOG.md` 同时含 `contract-v1.md §4.2` 与 `31 行`。
- T5-A6：`git status --porcelain -- docs/api/contract-v1.md` → 空输出（契约只读）。
- commit：`git add client-mock docs/api/DRIFT-LOG.md`；message `feat(m2mock): U-UI-02 T5 契约对账门（REST30/WS31 行级）+ DRIFT-LOG 一条`。

### T6 录证（纯验证，零 commit）

mock 冒烟实录，全部在**仓库根**执行（CWD 陷阱：重定向路径不得写进带 `cd client-mock` 的命令串）：

1. 起服务：用 Bash 工具 run_in_background 执行 `go run .`（工作目录 client-mock）——后台任务输出即服务日志；不打 HTTP 访问日志（mock 简化）。
2. curl 序列（`BASE=http://127.0.0.1:8091/api/v1`，每命令单行自带变量定义；**每条命令与完整响应体以 `| tee -a` 形式 append 进 `.campaign/evidence/ui/u02-mock-run.log`**——日志内容 = curl 输出，非服务日志）：
   a `curl -s $BASE/health` → 200 含 capabilities；
   b `curl -s -X POST $BASE/devices/register -H "Content-Type: application/json" -d '{"public_key":"dGVzdC1rZXk","platform":"windows","name":"smoke-sender"}'` → 200（register 不校验 key 形态，dev 简化；**取响应里 token 供后续**，每条后续命令自带 `-H "Authorization: Bearer <token>"`，token 手工从上步响应抄入）；
   c `curl -s $BASE/devices/dev-receiver-01/presence -H ...` → online:false；
   d `curl -s -X POST $BASE/pair/prepare -H ... -d '{"key":"AF7K-2M9Q"}'` → need_confirm:true；
   e `curl -s -X POST $BASE/pair -H ... -H "Idempotency-Key: smoke-1" -d '{"key":"AF7K-2M9Q","files":[{"rel_path":"a.txt","size":10}]}'` → 409 RECEIVER_OFFLINE（offline 竞态拦截）；
   f `curl -s -X POST http://127.0.0.1:8091/__mock/receiver/online -d '{"online":true}'` → 204/200；
   g 再 pair（**换 Idempotency-Key: smoke-2**——smoke-1 的 409 不入幂等缓存但换 key 免歧义）→ `{"session_id",...,"state":"pending"}`，记下 session_id；
   h `curl -s -X POST http://127.0.0.1:8091/__mock/scenario -d '{"name":"happy","session_id":"<g 的 session_id>"}'` → 200；
   i 轮询 `curl -s $BASE/sessions/<id> -H ...`（sleep 1 循环，最多 15s）直至 state=completed。
3. 每步命令+响应摘录追加进证据 md 新节「T6 运行实录」（reconcile md 末尾 append）。
4. 验证：`grep -c "409" .campaign/evidence/ui/u02-mock-run.log` → ≥1；`grep -c "completed" .campaign/evidence/ui/u02-mock-run.log` → ≥1。
5. 停服务：`taskkill //F //IM client-mock.exe 2>/dev/null || true`（Git Bash 双斜杠防 MSYS 路径改写；go run 的产物名 = client-mock.exe）；随后 `git status --porcelain | grep -v "^??" | wc -l` → `0`（工作树干净，证据件全部在 gitignore 域）。

## 执行编排预分配

coding 主导（ENGINE = caliber:coder dispatch）→ 免产预分配表；审查席 = 编排者独立复核（重跑 T1-A1、T2-A3、T4-A1、T4-A5、T5-A1~A5 + diff 审阅）。

## 风险登记

| ID | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|
| R1 | coder/websocket 下载失败（GOPROXY 网络） | T1 | 可逆 | 重试 ×2；仍败上报（server 侧已用过该库，模块缓存大概率命中） |
| R2 | 8091 端口占用 | T6 运行实录 | 可逆 | 换 MOCK_ADDR=127.0.0.1:8092 记 ruling |
| R3 | contract-v1.md 表格形态使 parser 偏差（合并行/转义管道） | T5 | 可逆 | 行数断言 30/31 兜底：不符即 FAIL 定位；parser 只认「反引号方法+反引号路径」行形态，§0/§1/§2 等非端点表天然不命中（§1/§2 表无方法列双反引号行——实测其行首列为文字非 \`METHOD\`） |
| R4 | -race 下场景 goroutine 数据竞态 | T4/T5 | 可逆 | store 全程 mutex；race 报错即修，不豁免 |
| R5 | 假绿家族（learnings）：fake conn/串行化 | 验证可信度 | — | T4 全部真栈+真并发；禁 fakeConn |

## 技能消费裁定

routing.yaml 缺席（实测 2026-09-25）→ 工序 4 Phase 2 按规则跳过。编排者裁定：全部任务为确定性代码实现 + 命令执行，无外部领域组件预绑定；执行引擎 = caliber:coder dispatch，审查席 = 编排者。

## 停止点委托备案

同 U-UI-01：可逆偏离记 ruling 继续（如 R2 换端口）；不可逆/危险（预见为零）才停。
