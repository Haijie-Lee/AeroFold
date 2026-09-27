# U-C-01 invoke 骨架 + 契约批 — plan

- 定级：ML（caliber 1.6.1，引擎路径 coding-forge）
- 日期：2026-09-26；分支：`2026-09-26-u-c-01-invoke-contract`（已切）
- 编排身份：campaign aerofold-client 程序单元 U-C-01；brief = `.campaign/program/U-C-01-brief.md`；生存包 = `.campaign/program/aerofold-client-resume-note.md`；还账 = `.campaign/program/U-C-01-result.md` 五行包；门证据 = `.campaign/evidence/client/c01-invoke-contract.md`
- 选材产物：`.gotmp/u-c-01-xuancai.md`（18 条实证事实 + 6 族 learnings 陷阱 + 5 风险候选，全部带出处）

## §1 对齐快照节（ML：方案确认记录）

本单元方案确认在程序级完成，单元级折叠（台账 Ruling 已落 `.caliber/exec/2026-09-26-u-c-01-invoke-contract/progress.md`）：

1. **程序级 deep-probe 双轨对照（2026-09-26）**：主轨发现「双端传输引擎本体不存在」（crates/* 合计 883 行，全仓零 chunk/bitmap/resume）；挑战轨发现 acceptance/ 基座已存在（36 AC 全 BLOCKED-IMPL）。合并产出三程序 DAG：aerofold-client(4 单元) → aerofold-recv(4) → aerofold-proof(4)。
2. **用户批准（2026-09-26）**：「第三条还是希望出bundle版本……UDP端口你需要的放行的话告诉我原因……其他两条按推荐」——DAG 全案批准；bundle 版（U-P-03）；临时密钥轮换 UI 保持最小；SG 自助放行已执行（3478/3479/udp 双规则生效，stunprobe classify=NAT2 实证）。
3. **U-C-01 单元范围**（brief 授权，不多不少）：
   - A 块：client invoke 骨架——src-tauri 真命令面（register_device / presence_start / presence_status / session_get）+ React 最小消费；
   - B 块：server 四修——KI-008（限流盲区）、connecting 桶（Sweep 第四桶）、Idempotency-Key 执法（契约 §2.4 三端点）、KI-015（measured_mbps 上界）；
   - C 块：契约 v1.1 → v1.2 MINOR + TODO/KI 触发处置。
4. **明确不做**（越界即退回）：chunk/bitmap/断点续传（U-C-02）；relay-usage 重试策略与 UI 全量接线（U-C-03）；TS legacy 身份源全迁（U-C-03）；真 NAT punch 补证（U-R-04）；签名/公证/ICP/自动更新（私人工具裁剪锤，用户 2026-09-26 裁定）。

## §2 Global Constraints

- **GC1 脱敏（G4/G6）**：sid/票值输出一律 `%.8s` 截断；`M2RELAY_TOKEN`/`M2RELAY_TICKET_KEY` 真值与 32-hex 形态禁入 git/文档/证据/命令行回传。
- **GC2 git 纪律**：显式路径 `git add`（禁 `-A`/`-u`）；执行者（coder）**不 push**，push 由编排者在 T0/T5/T10 后执行；`.campaign/`、`.caliber/` 永不入 git；不碰用户未跟踪文件（`tools/count_loc.py` 等）。
- **GC3 Go**：一律 `cwd=server/` 且 `GOCACHE=F:/workspaces/AeroFold/.gotmp/.gocache`（禁写 C 盘）。
- **GC4 Rust**：火绒拦 rustup shim，cargo 一律直调 `C:/Users/Administrator/.rustup/toolchains/stable-x86_64-pc-windows-msvc/bin/cargo.exe`（plan 内写作 `$CARGO`）。
- **GC5 Bash 长脚本**：>4KB 一律先 Write 落盘再执行（静默截断=exit 0 假成功，2026-09-22 实证）。
- **GC6 数据面零回归铁律**：单元收口时 `git diff main -- server/internal/relay/ crates/ tools/quicprobe server/internal/tus/` 必须为空（本单元 brief 未授权数据面改动；B 块动的 httpapi/session 属控制面，合法）。
- **GC7 commit 时点（规则 F 操作化）**：每任务验证通过后**立即** commit（显式路径），再进下一任务；消息前缀 `fix(U-C-01)`/`feat(U-C-01)`/`docs(U-C-01)`。
- **GC8 FAIL 分诊协议（规则 E）**：断言 FAIL 时先逐行分解复核期望值推导，再裁定改实现还是改断言；改断言必须登记 §9 执行期勘误并附分解。
- **GC9 块边界锚（规则 G）**：禁绝对行号导航；定位一律用「函数名/注释锚/逐字文本引用」。本 plan 内出现的 `:NNN` 均为写稿时观测值，仅供方向参考，执行以文本锚为准。
- **GC10 skip≠证据**：本地无 docker，凡 `@Integration` 语义（真 PG/真 Redis）测试本地 skip 合法但不作证据；T0 后立即 CI workflow_dispatch 早跑基线，T5 后复跑取证，evidence 留 `<<CI-RUN-ID>>` 占位并回填。
- **GC11 契约修订纪律**：v1.2 = MINOR（只增不改语义）；T5 的全部逐字替换文本以 §5-T5 为准，**字符串本身即审查对象**（规则 A）；修订模式 = REVISION（契约 §0）。
- **GC12 Tauri 独立 workspace**：`client/src-tauri` 保持独立 `[workspace]`（M2 裁定不得并入根 workspace）；依赖版本在 `client/src-tauri/Cargo.toml` 直接钉版。

## §3 Review Focus（独立审查者重点，≤5）

1. 契约矩阵 C-6（connecting 桶 60s 阈值 + 无迁移仅审计事件）与 C-7（Idempotency Redis SET NX EX + 409 形态）两条裁决是否过度/不足。
2. T5 全部逐字替换字符串本身的正确性（不看意图，只看字符串说了什么——规则 A）。
3. T8 presence 核心的可测性切分（EventSink trait + 可配心跳间隔）是否真能让心跳/重连脱离 AppHandle 单测。
4. KI-008 修复面是否恰为 KI 条目授权的「challenge 401 + token 验签前三分支」四处（不多不少）；既有成功路径 Record(true) 不得受影响。
5. T10 真链冒烟判据（60s 无 1001 + 假 sid 404 语义 + rustls TLS1.3 过 KI-018 干扰面）是否足以证明「invoke 骨架真链通」。

## §4 契约矩阵

| ID | 契约（锁定文本/形态） | 依据锚 |
|---|---|---|
| C-1 | 设备鉴权链（client/e2e/flow.mjs REAL_MODE 实证逐字）：①注册 `POST /api/v1/devices/register`，body `{public_key, platform, name}`（public_key = raw 32B 公钥 base64 **std 带填充**）→ 响应 `{device_id, server_nonce}`，**无 token**；②换票 `POST /api/v1/devices/auth/challenge`，body `{device_id}` → `{nonce}`；签名 = ed25519_sign(secret, `"aerofold:device-auth:" + nonce` 的 UTF-8 字节)，输出 **base64 std**；`POST /api/v1/devices/auth/token`，body `{device_id, nonce, signature}` → `{device_token}`；③WS 鉴权：**独立 challenge**（nonce 单次使用，register 的 server_nonce 弃用），连 `wss://{host}/api/v1/ws`，首帧**扁平 JSON** `{"device_id","nonce","signature"}`（无 type/payload 信封）；成功=**静默**（直接进入读循环），失败=close **4401**。前缀唯一出处 `server/internal/auth/nonce.go:26`（`CanonicalNoncePrefix = "aerofold:device-auth:"`），Rust 侧 const 逐字镜像并附交叉引用注释。REST 鉴权头 = `Authorization: Bearer {device_token}`（镜像 client/src/lib/api/rest.ts 既有约定）。 | flow.mjs :40-75/:128-170；devices.go:298；ws.go :129 |
| C-2 | 心跳帧：文本帧 `{"type":"heartbeat"}`，每 15s（`HEARTBEAT_INTERVAL_MS=15000`）；服务端 45s 判死窗；ping/pong 库内部处理不触 presence。 | flow.mjs；server/internal/httpapi/ws.go :250 |
| C-3 | Tauri 命令面（签名锁定；`app: tauri::AppHandle` 为框架注入参）：`register_device(server: String, app: AppHandle) -> Result<DeviceInfo, CmdError>`；`presence_start(server: String, app: AppHandle) -> Result<(), CmdError>`（幂等：同 server 重复调用返回 Ok）；`presence_status() -> Result<PresenceInfo, CmdError>`（纯内存态，无需 app）；`session_get(server: String, session_id: String, app: AppHandle) -> Result<SessionInfo, CmdError>`（需 app 取身份得 device_token）。**壳/核切分**：命令壳只解 dir+调内核，内核 `*_core(dir, …)` 为纯逻辑可测（单测与 T10 live smoke 走内核，不经 tauri 壳）。事件：`presence://status`，payload = PresenceInfo。 | 本 plan §5-T7/T8 Interfaces |
| C-4 | 数据结构（serde 字段名逐字）：`DeviceInfo{device_id: String, created: bool}`；`PresenceInfo{online: bool, since_unix: u64}`（Clone）；`SessionInfo{session_id, state, key_type, total_bytes: i64, transferred_bytes: i64, pause_reason: Option<String>, reject_reason: Option<String>, created_at, accepted_at: Option<String>, ended_at: Option<String>}`——字段逐字镜像 server `sessionResponse`（server/internal/httpapi/sessions.go `type sessionResponse struct`，json tag 为准）；`CmdError{code: String, message: String}`（Serialize；错误→协议码映射集中一处并注 CONVENTIONS）。 | sessions.go :122-137 |
| C-5 | KI-008 修复面：恰四处——challenge handler 401 分支 + token handler 验签前三分支（devices.go :273/:285/:294 观测值，以「返回 401 的 writeError 且位于 `verified` 计算之前」为判据），各补 `limiter.Record(r.Context(), ratelimit.KindIP, clientIP(r), false, now)`，Record 出错 → 500 不放行（镜像既有 :357 注释口径）。既有 Record(true) 两处（:212/:387）与 Record(verified) 两处（:304/:308）不得改动。 | docs/known-issues.md KI-008 行 |
| C-6 | connecting 桶：`const ConnectingSweepTimeout = 60 * time.Second`（裁决依据注释放 const 旁：NFR-2.7 打洞预算 ≤12s + relay_verifying 独立态不承担 + SweepInterval 15s×4 粒度）；Sweep 第四桶 `state='connecting' AND last_activity_at < now-60s` → `state='failed'`；**无 schema 迁移**（sessions 表无 fail_reason 列，0002_sessions.sql 实证），reason 走既有审计事件 `session.state` payload `{from:"connecting",to:"failed",reason:"connect_timeout"}`（0002_sessions.sql :47-48 注释约定）；`SweepResult` 增 `ConnectTimeout []string`；无出站 WS 事件（镜像既有三桶口径）；状态机边 connecting→failed 已存在（state.go :57-58），零改动，仅补一条单测钉住；**sweeper 接线**：`internal/httpapi/sweeper.go` `dropTerminalCandidates` 桶数组增 `res.ConnectTimeout`（候选缓存 Drop 覆盖第四桶——TODO 2026-09-22 行危害原文即「滞留 connecting 会话候选缓存不 Drop」）。 | service.go `func (s *Service) Sweep`；state.go :57-58；sweeper.go :90-99 |
| C-7 | Idempotency 执法：仅三端点 `/pair`、`/sessions/{id}/candidates`、`/diag/checks`（契约 §2.4 逐字）。中间件序：①缺头 → 400 VALIDATION_FAILED（`details.fields[0]="Idempotency-Key"`，字符串数组形=全仓约定，禁对象形）；②头非法（空/>128 字符/非可打印 ASCII）→ 400 同上；③`SET idem:v1:{method}:{path}:{key} "IN_FLIGHT" NX EX 86400` 原子门——成功=放行并在响应完成后 `SETEX` 快照 `{status, body_sha256, body}`（5xx 则 `DEL` 占位允许重试）；失败=GET 旧值：`IN_FLIGHT` → 409 IDEMPOTENCY_CONFLICT（"request in flight"）；否则比对请求体 sha256，同体重放（原 status+body，响应头 `Idempotency-Replayed: true`），异体 → 409 IDEMPOTENCY_CONFLICT。body 读取上限 1MiB，超限 → 413 PAYLOAD_TOO_LARGE。Redis 访问锚 = `internal/presence/presence.go` 的 redisc 用法（彩排实证：ratelimit 走 PG 非 Redis，不得镜像）；`internal/redisc/redisc.go` 现无 SetNX——本单元新增 `SetNX(ctx,key,val,ttl) (bool,error)` 包装（T3 commit 含该文件）。 | 契约 :84 逐字；presence.go；redisc.go |
| C-8 | KI-015：`const maxMeasuredMbps = 100000.0`（依据：NUMERIC(8,2) 上限 999999.99 的 1/10 安全边，远超真实链路）；path 上报 handler（锚：sessions.go :447 观测值附近的非负校验）增上界校验，违例 → 400 VALIDATION_FAILED，details 构造 = `map[string]any{"fields": []string{"measured_mbps"}}`（字符串数组形，sessions.go:469 等全仓约定）。 | docs/known-issues.md KI-015 行 |
| C-9 | src-tauri 依赖钉版（Cargo.toml 直接钉，独立 workspace）：`serde = { version = "1", features = ["derive"] }`；`serde_json = "1.0.151"`；`tokio = { version = "1", features = ["macros","rt-multi-thread","net","time","sync","io-util"] }`；`tokio-tungstenite = { version = "0.30.0", features = ["rustls-tls-webpki-roots"] }`；`rustls = { version = "0.23", default-features = false, features = ["logging","std","tls12","ring"] }`（learnings：必须恰激活 ring provider）；`futures = "0.3.34"`；`reqwest = { version = "0.12", default-features = false, features = ["rustls-tls","json"] }`；`ed25519-dalek = { version = "2.2", features = ["rand_core"] }`；`rand = "0.8"`；`base64 = "0.23.1"`；`sha2 = "0.10"`。**负向**：lock 文件禁现 aws-lc（根仓 R1 纪律，Windows 构建炸点）——若 reqwest 的 rustls-tls 拉入 aws-lc-rs，换 `rustls-tls-no-provider`+手工 roots 组合重试。 | 根 Cargo.toml 镜像 + 2026-09-24 learnings §3 |
| C-10 | 身份存档：dir 解析序 = **`AEROFOLD_IDENTITY_DIR` env override 优先**（单测/T10 live smoke 注入通道）→ 否则 `{app_data_dir}/aerofold/`（壳层 tauri path API 解析后注入内核，执行时实测实际路径并注释）；identity.json 格式 `{version:1, device_id, secret_key_b64, token, server, registered_at}`（secret_key_b64 = 32 字节种子 base64 标准填充；token = C-1 换票所得 device_token）；unix 权限 0600（Windows 注记默认 ACL）；加载三分支：不存在=新建 / 存在且合法=加载 / 存在但损坏=**显式报错**（禁静默重建——身份静默丢失不可接受）。 | 本 plan §5-T6 |
| C-11 | React 消费面：`client/src/lib/api/invoke.ts` 薄层导出 `registerDevice/presenceStart/presenceStatus/sessionGet/onPresenceStatus`（类型与 C-4 逐字对应，camelCase→snake_case 映射以 serde 输出为准实测）；Onboarding 增最小「连接服务器」动作（registerDevice→presenceStart）；presence 指示消费 `presence://status`。demo 模式（`?demo=N`）路径零改动。 | client/package.json；learnings 2026-09-25 §3 |
| C-12 | 公网入口：`https://203-0-113-10.sslip.io`（Caddy `/api/*` → server:8080 已上线 2026-09-26，公网四验过）；本机 curl/schannel 受 KI-018 干扰不可用作判据，真链判据一律走 Rust 客户端自身（rustls TLS1.3）。 | docs/runbooks/relay-operations.md :8 |

## §5 任务序列

> 画像格式：类型（修bug/新增/文档/操作/验收）× 复杂度（机械/判断/集成）。验证命令期望值为 2026-09-26 实测基线或本 plan 新引入串；凡 `grep` 期望给「行数/次数」双数（规则 C）。

### T0 钉版 + 骨架地基 + CI 早跑（操作×机械）

1. 读 `client/src-tauri/Cargo.toml`；按 C-9 全表加依赖（保留独立 `[workspace]` 空表，GC12）。
2. `cd client/src-tauri && $CARGO build` → 期望 `Finished`（首跑拉依赖耗时正常）；若 ed25519-dalek/rand 组合解析失败 → R-6 路径：改 pin `ed25519-dalek = "2.1"` + `rand = "0.8"` 重试一次，仍败则升级编排者。随后 `grep -c "aws-lc" client/src-tauri/Cargo.lock` → 期望 **0**；非 0 按 C-9 负向注换 feature 组合重试（F-13）。
3. 在 `client/src-tauri/src/lib.rs` 增最小测试证明 cargo test 可行（R-4）：
   ```rust
   #[cfg(test)]
   mod smoke {
       #[test]
       fn t0_cargo_test_runs() {
           assert_eq!(1 + 1, 2);
       }
   }
   ```
4. `$CARGO test` → 期望 `test result: ok. 1 passed`。
5. commit（路径：`client/src-tauri/Cargo.toml client/src-tauri/Cargo.lock client/src-tauri/src/lib.rs`）。
6. **编排者**：push 分支 + `gh workflow run server-ci.yml --ref 2026-09-26-u-c-01-invoke-contract` 早跑基线（U-M2-06 教训：SQL/Redis 类错误爆炸点提前）；run id 记入台账。

验证：步骤 2/4 输出如上；`git status` 无本任务之外的新增改动（plan 文档/docs 既有状态除外，F-9）。

### T1 KI-008：四处 401 分支补 Record(false)（修bug×机械→集成）

锚：server/internal/httpapi/devices.go。

1. 先读 docs/known-issues.md KI-008 行（授权面=「challenge 401 与 token 验签前三分支 401」）。
2. 定位 challenge handler 中返回 401 的分支（块锚：`:209` 注释「401/429 的挑战不计数」所在函数内，`writeError(...StatusUnauthorized...)` 形态）与 token handler 中位于 `verified` 计算之前的三处 401 分支（观测 :273/:285/:294）。**判据式定位**：四处都必须满足「返回 401 且此前无任何 Record 调用」。
3. 每处在 `writeError` 前插入——**外层必须包 `if limiter != nil`**（devices.go 明载「Limiter nil 跳过（A3 nil 容忍）」，Record 为指针方法直 deref，nil 即 panic；F-7）：
   ```go
   if limiter != nil {
       if err := limiter.Record(r.Context(), ratelimit.KindIP, clientIP(r), false, now); err != nil {
           // Record 失败 500 不放行（镜像既有 :357 口径）
           ...（镜像同函数内既有 Record 错误处理形态）
       }
   }
   ```
   `now` 变量名以函数内既有为准（实测：各 handler 顶部均有 `now := time.Now().UTC()`，401 分支处已在作用域）。
4. 断言更新（锚：ratelimit_integration_test.go）：新增/更新用例——对三分支各打 N 次 401 请求（N=既有用例的锁阈值口径，镜像既有暴力锁定用例形态），断言第 N+1 次得 429；challenge 401 分支同法一条。**每次 401 请求前必须经 challenge 取新鲜 nonce**（nonce 单次使用，复用会全落同一分支=混打假绿，F-11）；各分支断言 401 message 逐字（执行时从 devices.go 实文抄录三分支 message）防分支混打。本地 skip 合法（GC10）。
5. `go test ./internal/httpapi/ -run 'Challenge|Token|Lockout|IPLimit' -v` 本地非集成用例全绿（既有集成用例实名 TestDeviceLockoutChain/TestIPLimitTriggers429，F-10）；`go build ./...` 绿；`go vet ./...` 绿。
6. commit（`server/internal/httpapi/devices.go server/internal/httpapi/ratelimit_integration_test.go`）。

验证（负向，规则 H）：`grep -c "ratelimit.KindIP, clientIP(r), true, now" server/internal/httpapi/devices.go` → 基线 2 行，改后仍 **2 行**（成功路径不受影响）；新增 false 记录 `grep -c "ratelimit.KindIP, clientIP(r), false, now" server/internal/httpapi/devices.go` → 改前 0 行（先跑基线确认），改后 **≥4 行**。

### T2 connecting 桶（新增×集成）

锚：server/internal/session/service.go（Sweep :314/:324 观测）、state.go。

1. 读既有三桶实现（ConfirmExpired/IdleExpired/Abandoned）与审计事件写入形态，全程镜像。
2. `service.go` 增 `const ConnectingSweepTimeout = 60 * time.Second` + 裁决依据注释（C-6 逐字口径）。
3. `SweepResult` 增 `ConnectTimeout []string`；Sweep 增第四桶 SQL（`state='connecting' AND last_activity_at < $now-60s` → `state='failed'`），事务与事件写入形态镜像既有桶（payload `{"from":"connecting","to":"failed","reason":"connect_timeout"}`）。
3b. **sweeper 接线（C-6 末段，F-2）**：`internal/httpapi/sweeper.go` `dropTerminalCandidates` 桶数组追加 `res.ConnectTimeout`；`sweeper_test.go` 既有三桶用例扩为四桶。
4. 单测（state 机，非集成）：`connecting → failed` 边存在（state.go :57-58 钉住，防回归）。
5. 集成测试（锚：service 既有 sweep 集成用例）：fake clock 造 connecting+超龄会话 → Sweep 后 state=failed、`ConnectTimeout` 含该 id、审计事件落库。本地 skip（GC10）。
6. 调用方扫描：`grep -rn "SweepResult" server/internal/ | grep -v _test`——凡结构字面量/字段消费点同步编译通过（`go build ./...`）。
7. commit（`server/internal/session/ server/internal/httpapi/sweeper.go server/internal/httpapi/sweeper_test.go`）。

验证：`go test ./internal/session/ -v` 非集成全绿；`grep -c "ConnectTimeout" server/internal/session/service.go` → ≥2（struct 字段+桶填充）；负向：`grep -c "fail_reason" server/internal/store/migrations/0002_sessions.sql` → **0**（确认无迁移）。

### T3 Idempotency-Key 执法中间件（新增×判断→集成）

锚：server/internal/httpapi/（新文件 idempotency.go / idempotency_test.go）；路由注册锚：router 中三端点注册行。

1. 按 C-7 全流程实现 `IdempotencyMiddleware(store IdemStore) func(http.Handler) http.Handler`；`IdemStore` 接口（Get/SetNX/SetEx/Del，ctx 首参）实现走 redisc 包装（锚=`internal/presence/presence.go` 用法；`internal/redisc/redisc.go` 新增 `SetNX(ctx,key,val,ttl) (bool,error)` 包装，本任务 commit 含该文件，F-3）。机制两点锁定：①redis key 的 `{path}` = `r.URL.Path` **实际路径**（含真实 session id，重放域=同资源路径）；②响应捕获 = 包装 `http.ResponseWriter` 记录 status+body（5xx 判定以捕获 status 为准；包装体须透传 Flusher/Hijacker 接口断言——WS 端点不在三端点内，hijack 风险不适用，注释说明即可）。
2. 仅包裹三端点：`/pair`、`/sessions/{id}/candidates`、`/diag/checks`（路由注册处逐字确认路径模板）。
3. 单测（内存 fake store，全本地可跑，用例≥7）：①缺头 400 field=Idempotency-Key；②非法头 400；③首次 200 + 同 key 同体重放（status/body 一致 + `Idempotency-Replayed: true`）；④同 key 异体 409 IDEMPOTENCY_CONFLICT；⑤IN_FLIGHT 并发 409；⑥5xx 后占位已 DEL（重试可过）；⑦非三端点路径直通。
4. 集成测试（真 Redis，本地 skip→CI）：首请求+重放全链一条。
5. commit（`server/internal/httpapi/idempotency.go server/internal/httpapi/idempotency_test.go server/internal/redisc/redisc.go server/internal/httpapi/router*.go` 以实际为准）。

验证：`go test ./internal/httpapi/ -run Idempotency -v` 全绿（用例数 ≥7）；负向：非包裹端点（如 `/sessions` POST）无 `Idempotency-Replayed` 头（用例⑦断言）。

### T4 KI-015：measured_mbps 上界（修bug×机械）

锚：server/internal/httpapi/sessions.go path 上报 handler（:447 观测附近的非负校验）。

1. 增 `const maxMeasuredMbps = 100000.0` + 依据注释（C-8 逐字口径）。
2. 校验序：既有非负校验旁增上界分支，违例 → 400 VALIDATION_FAILED，details 构造 = `map[string]any{"fields": []string{"measured_mbps"}}`（镜像既有字符串数组形，锚 sessions.go:469，禁对象形，F-4）。
3. 测试三用例：`100000` → 非 400（进入后续语义，按 handler 既有成功/前置形态断言）；`100000.01` → 400 + `details.fields[0]="measured_mbps"`；`999999` → 400（KI-015 原事故值钉住）。
4. commit（`server/internal/httpapi/sessions.go` + 对应测试文件）。

验证：`go test ./internal/httpapi/ -run 'Path|MeasuredMbps' -v` 全绿。

### T5 契约 v1.2 + TODO/KI 处置（文档×集成）

> 本节全部「旧/新」文本为逐字替换（规则 A：字符串即审查对象）。定位以文本锚为准（GC9）。

1. `docs/api/contract-v1.md` 五处逐字编辑：
   - **E1 标题行**：旧 `# AeroFold API 契约 v1.1（定版）` → 新 `# AeroFold API 契约 v1.2（定版）`。
   - **E2 版本行**：旧 `> 版本：v1.1（2026-09-26，U-M2-08 REVISION/MINOR：解除在途扩展标注/§4.2 事件数叙述修正/§3.9 peer_device_id 补载/Idempotency-Key 实施状态注记）` → 新 `> 版本：v1.2（2026-09-26，U-C-01 REVISION/MINOR：§2.2 新增 IDEMPOTENCY_CONFLICT/§2.4 Idempotency-Key 实施状态翻正/§3 /sessions/{id}/path measured_mbps 上界）`。
   - **E3 §2.4 幂等行**：旧 `| 幂等 | 变更类 POST 支持 \`Idempotency-Key\` 头（24 h 内重放返回首次结果）；\`/pair\`、\`/sessions/{id}/candidates\`、\`/diag/checks\` 强制支持【新增·G2】**实施状态：服务端执法端点暂无（tracked：docs/TODO.md 2026-09-22 行）** |` → 新 `| 幂等 | 变更类 POST 支持 \`Idempotency-Key\` 头（24 h 内重放返回首次结果）；\`/pair\`、\`/sessions/{id}/candidates\`、\`/diag/checks\` 强制（缺头 400 VALIDATION_FAILED，details.fields[0]="Idempotency-Key"）【新增·G2】**实施状态：服务端已执法（2026-09-26 U-C-01：Redis SET NX EX 24h 快照重放/同 key 异体或在途并发 409 IDEMPOTENCY_CONFLICT）** |`。
   - **E4 §2.2 错误码表**：锚 `| \`SESSION_STATE_CONFLICT\` | 409 | 当前会话状态不允许该操作（如已 completed 再 accept） | 通用 |` 行，**其后插入** `| \`IDEMPOTENCY_CONFLICT\` | 409 | 同 Idempotency-Key 异请求体重放，或同 key 请求在途并发 | 通用（U-C-01） |`。
   - **E5 §3 path 行**：旧 `| \`POST\` | \`/sessions/{id}/path\` | 建链结果上报（C5）：\`{path_type, measured_mbps, rtt_ms}\`，\`path_type ∈ lan\|ipv6\|udp_punch\|tcp_punch\|relay\`；用于成本归因/排障/配额 |` → 新 `| \`POST\` | \`/sessions/{id}/path\` | 建链结果上报（C5）：\`{path_type, measured_mbps, rtt_ms}\`，\`path_type ∈ lan\|ipv6\|udp_punch\|tcp_punch\|relay\`；\`measured_mbps ∈ [0, 100000]\`，违则 400 VALIDATION_FAILED（details.fields[0]="measured_mbps"）；用于成本归因/排障/配额 |`。
   - **E6 changelog**：锚 `> 2026-09-26 U-M2-08（REVISION/MINOR）：解除 §3.6/§4.2【在途扩展】标注（U-M2-03 定版）；§4.2 标题事件数 30→31（以表体为准）；§3.9 diag checks 请求体补 \`peer_device_id\` 必填；§2.4 Idempotency-Key 行补实施状态注记。` 行，**其后新增行** `> 2026-09-26 U-C-01（REVISION/MINOR）：§2.2 新增 \`IDEMPOTENCY_CONFLICT\` 409；§2.4 Idempotency-Key 实施状态翻正（三端点执法已上线）；§3 \`/sessions/{id}/path\` 增 measured_mbps ∈ [0, 100000] 上界（KI-015）。`。
2. `docs/known-issues.md`：KI-008 行处置列尾追加 `【2026-09-26 U-C-01 关闭】四分支补 Record(false)+断言更新（T1）`，状态 `open→closed`；KI-015 行同法追加 `【2026-09-26 U-C-01 关闭】上界 100000 落地（T4）+契约 v1.2 入契`，`open→closed`。
3. `docs/TODO.md`：grep 定位 2026-09-22 connecting 行、2026-09-22 Idempotency 行、2026-09-25 peer_device_id 行——仍 open 的按表内既有关闭惯例标关闭（证据列指 U-C-01 + CI run）；已关闭的不动，登记 §9 勘误。
4. commit（`docs/api/contract-v1.md docs/known-issues.md docs/TODO.md`）。
5. **编排者**：push + workflow_dispatch 复跑（T1-T4 集成面取证），run id 回填台账。

验证（行数/次数双给，先跑基线）：`grep -c "IDEMPOTENCY_CONFLICT" docs/api/contract-v1.md` → 改前 0 行，改后 **4 行**（E2 版本行/E3 幂等行/E4 表行/E6 changelog 各一）；`grep -o "IDEMPOTENCY_CONFLICT" docs/api/contract-v1.md | wc -l` → **4 次**；`grep -c "实施状态：服务端执法端点暂无" docs/api/contract-v1.md` → **0**（负向，旧串必须消失）；`grep -c "v1.2" docs/api/contract-v1.md` → **2 行**（E1 标题+E2 版本行；基线 0，F-5）；`grep -c "100000" docs/api/contract-v1.md` → ≥2。

### T6 src-tauri 身份模块（新增×集成）

锚：client/src-tauri/src/（新文件 identity.rs，lib.rs 增 `pub mod identity;`）。

1. 按 C-10 实现：`pub struct Identity { device_id, secret_key: [u8;32], token, server, registered_at }`；`load_or_none(dir) -> Result<Option<Identity>, IdentityError>`（三分支语义：不存在 Ok(None)/合法 Ok(Some)/损坏 Err）；`generate() -> Identity`（ed25519-dalek SigningKey，rand 0.8 OsRng）；`save(dir, 0600-unix)`；serde 存取格式 C-10 逐字。
2. 公钥导出 `pub fn public_key_b64(&self) -> String`（base64 标准填充——learnings：GNU 工具拒无填充）。
3. 单测（cargo test，≥4）：种子→公钥确定性；save/load 回环；损坏文件 → Err（非静默重建，负向断言：文件内容未被改写）；不存在 → Ok(None)。
4. commit（`client/src-tauri/src/identity.rs client/src-tauri/src/lib.rs`）。

验证：`cd client/src-tauri && $CARGO test` → `test result: ok`（passed 数 = 1 基线 + 本任务 ≥4）。

### T7 REST 客户端 + register_device 命令（新增×集成）

锚：client/src-tauri/src/（新文件 rest.rs、commands.rs）；契约锚：`docs/api/contract-v1.md` §3 中 `POST` `/devices` 行（执行时读取请求/响应逐字形态并镜像，禁止凭记忆造字段）。

1. `rest.rs`：reqwest Client 薄封装（base_url 注入；`Authorization: Bearer {token}` 头形态以 client/src/lib/api/rest.ts 既有约定镜像——执行时读 rest.ts 锚确认）；`pub async fn post_json<T: DeserializeOwned>(...) -> Result<T, RestError>`。
2. `commands.rs`：**壳/核切分（C-3/C-10）**——内核 `register_device_core(client: &reqwest::Client, dir: &Path, server: &str) -> Result<DeviceInfo, CmdError>` 纯逻辑（load_or_none → 已存在返回 `DeviceInfo{created:false}`；不存在则按 C-1 全链：generate → `POST /devices/register` → 换票（`POST /devices/auth/challenge` → 签名 → `POST /devices/auth/token`，得 `device_token`）→ 持久化 identity.json（C-10 的 `token` 字段 = device_token）→ 返回 `DeviceInfo{created:true}`）；tauri 壳 `register_device(server, app)` 只解 dir（`AEROFOLD_IDENTITY_DIR` env 优先 → 否则 `app.path().app_data_dir()/aerofold`）+ 调内核。错误统一 `CmdError{code,message}`（HTTP status→协议码映射表集中 commands.rs 一处注释，CONVENTIONS 落点）。
2b. **lib.rs 注册（F-8）**：`pub mod rest; pub mod commands;` + Builder 链增 `.invoke_handler(tauri::generate_handler![register_device])`——漏注册则 T9 invoke 必报 command not found。
3. 单测（≥3，手卷 `tokio::net::TcpListener` 最小 HTTP 应答器，禁新 dev 依赖；应答器须依次服务 register/challenge/token 三端点）：注册+换票成功路径（断言三请求体形态、token 落盘、DeviceInfo.created=true）；已存在短路（断言零出站请求——负向：测试服务器收到 0 连接）；换票 401 → CmdError.code 映射正确。
4. commit。

验证：`$CARGO test` passed 数净增 ≥3；`$CARGO build` 绿。

### T8 presence WS 模块 + 命令 + 事件（新增×判断→集成）

锚：client/src-tauri/src/（新文件 presence.rs）；服务端锚：server/internal/httpapi/ws.go + devices.go challenge 端点。

1. **可测性切分（Review Focus 3）**：核心 `PresenceCore<S: EventSink>` 纯逻辑（challenge→sign→connect→auth 帧→心跳循环→断线重连退避 1s/2s/5s/10s/30s 封顶、成功重置）；`trait EventSink { fn emit_status(&self, p: PresenceInfo); }`；心跳间隔为构造参数（生产 15s，测试 50ms）。tauri 薄壳：AppHandle emit `presence://status` 适配 EventSink。
2. 鉴权字节序（C-1 已钉死）：前缀 = `"aerofold:device-auth:"`（唯一出处 server/internal/auth/nonce.go:26，Rust const 逐字镜像+交叉引用注释）；签名 = `sign(secret, (prefix + nonce).as_bytes())`，输出 **base64 std 带填充**；WS 首帧扁平三键 `{device_id, nonce, signature}`；challenge = `POST /api/v1/devices/auth/challenge`。
3. `presence_start`：幂等（tokio::sync::Mutex 持有 `Option<PresenceHandle>`，同 server 重入 Ok）；`presence_status` 读当前态。壳/核切分同 T7：壳解 dir+AppHandle emit 适配 EventSink，内核可测。
3b. **lib.rs 注册扩展（F-8）**：`pub mod presence;` + `generate_handler!` 扩为四命令全列 `[register_device, presence_start, presence_status, session_get]`；`session_get` 壳解 dir → 加载 identity 得 device_token → REST `GET /api/v1/sessions/{id}`（Bearer）→ SessionInfo（C-4 逐字镜像 sessionResponse json tag）。
4. 单测（≥4，手卷 WS 测试服务器：tokio-tungstenite accept 于 TcpListener）：auth 帧字段断言（device_id/nonce/signature 三键齐、signature 可验）；心跳到达间隔 ∈ [40ms, 300ms]（测试间隔 50ms，下界防刷频上界容调度——learnings 强度纪律）；服务器主动 close → 至少 1 次重连且 EventSink 收到 offline→online 序列；challenge 401 → CmdError 且 emit offline。
5. capabilities 处置：`client/src-tauri/capabilities/default.json` 现为 `permissions: []`——T9 联调时若前端 listen 被拒（控制台权限错误），回填 `"core:event:default"`；本任务先不动（负向锚：`grep -c "core:event" client/src-tauri/capabilities/default.json` 基线 0）。
6. commit。

验证：`$CARGO test` 净增 ≥4；`grep -rn "presence://status" client/src-tauri/src/ | wc -l` → ≥1（事件名字面量住 AppHandle 适配壳，文件归属不限，F-15）。

### T9 React invoke 消费（新增×集成）

锚：client/src/lib/api/（新 invoke.ts）；client/src/ 内 Onboarding 与状态指示组件（执行时 glob 定位，组件名以仓库实况为准）。

1. `invoke.ts` 按 C-11 全量导出（类型与 C-4 对应；`@tauri-apps/api/core` invoke + `@tauri-apps/api/event` listen）。
2. Onboarding 最小接线：「连接服务器」动作 = registerDevice(server)→presenceStart(server)；server 默认值 `https://203-0-113-10.sslip.io`（C-12）。不重构既有 UI，不动 demo 模式分支。
3. presence 指示：订阅 onPresenceStatus 渲染在线/离线态（最小视觉：既有 StatusDot 或等价元素）。
4. `cd client && npm run build`（tsc && vite build）绿；`npm run lint` 绿；`npm run format:check` 若红则 `npm run format` 后复绿（格式化改动单独说明于 commit message）。
5. 事件权限联调（T8 步骤 5 的 fallback 点）：`npm run tauri dev` 手动冒烟一次（编排者可后台起），确认 register/presence/事件全链；若 listen 权限被拒 → capabilities 加 `"core:event:default"` 复验。
6. commit（`client/src/lib/api/invoke.ts client/src/**` 实际改动路径 + 可能的 `client/src-tauri/capabilities/default.json`）。

验证：build/lint 绿；负向：`grep -rn "?demo" client/src | wc -l` → 基线 **5 次**（2026-09-26 实测），改后 **≥5**（demo 路径零删除）；`grep -c "registerDevice\|presenceStart" client/src/lib/api/invoke.ts` → ≥2 行。

### T10 真链验收 + 证据收口（验收×集成，编排者 inline + 独立审查）

1. 全量绿：`cd server && go test -race ./...` → 期望 **26 行 = 24 ok + 2 `[no test files]`**（cmd/m2relay-ticket、internal/audit，彩排 F-12 实测；本单元不增包）；`go vet ./...` 绿；`cd client/src-tauri && $CARGO test` 全绿（passed 总数 = 各任务净增累加，执行时以台账逐任务记录值求和）；`cd client && npm run build && npm run lint` 绿。
2. CI 取证：`gh run list --branch 2026-09-26-u-c-01-invoke-contract` 取 T0/T5 两次 workflow_dispatch run id，三 job 全绿；evidence 中 `<<CI-RUN-ID>>` 全量回填。
3. 真链冒烟（C-12）：`client/src-tauri/tests/live_smoke.rs`——门控用**运行时 env 检查**（`if std::env::var("AEROFOLD_LIVE").is_err() { eprintln!("skipped: set AEROFOLD_LIVE=1"); return; }`，不用 `cfg(env)`——cargo 编译缓存会吞 env 变化致假跳过/假包含）：临时目录经 **`AEROFOLD_IDENTITY_DIR`** 注入，直调**内核**（`register_device_core` / presence core / session_get core，不经 tauri 壳，F-1）→ register(`https://203-0-113-10.sslip.io`) → presence 保持 60s（断言：无 1001/4401 close、presence_status.online=true）→ session_get(假 sid `00000000-0000-0000-0000-000000000000`) → 期望 CmdError.code 对应 404 SESSION_NOT_FOUND（证明鉴权通过+契约形态正确）。执行：`AEROFOLD_LIVE=1 AEROFOLD_IDENTITY_DIR=<临时目录> $CARGO test --test live_smoke -- --nocapture`，输出脱敏（GC1）后贴 evidence。**R-5 兜底**：若本机 KI-018 干扰致 TLS 失败（rustls 报 handshake/连接重置形态），如实记录环境限定，真链判据移交 U-C-03/U-R-04，升级编排者裁定门放行口径——禁伪造通过。
4. 零数据面回归（GC6）：`git diff main --stat -- server/internal/relay/ crates/ tools/quicprobe server/internal/tus/` → 期望空输出，贴 evidence。
5. golangci-lint 门禁盲区（learnings 陷阱 3）：本地无 golangci-lint 则以 CI test job 绿为证；若 CI 报 unused → `//nolint:unused // <设计理由>` 修法。
6. 写门证据 `.campaign/evidence/client/c01-invoke-contract.md`：四修 diff 摘要+测试实证（包数/用例名逐项）/契约 v1.2 diff 摘要/命令面清单/真链冒烟输出/CI run id/零回归断言/KI-008+KI-015+TODO 行关闭引用。
7. 写 `.campaign/program/U-C-01-result.md` 五行包（K21 契约：状态/交付/证据指针/残余/下一单元衔接）。
8. commit（docs+tests 路径），编排者 push。

## §6 验证总纲（阶段 5 全量）

| 面 | 命令 | 期望 |
|---|---|---|
| server 单测 | `cd server && GOCACHE=... go test -race ./...` | 26 行 = 24 ok + 2 no-test-files |
| server vet | `go vet ./...` | 干净 |
| rust | `cd client/src-tauri && $CARGO test` | 全绿（总数=台账累加） |
| 前端 | `cd client && npm run build && npm run lint` | 绿 |
| CI | 两次 workflow_dispatch | 三 job 全绿，run id 回填 |
| 真链 | `AEROFOLD_LIVE=1 $CARGO test --test live_smoke` | 60s 在线 + 404 语义（或 R-5 如实记录） |
| 零回归 | `git diff main --stat -- server/internal/relay/ crates/ tools/quicprobe server/internal/tus/` | 空 |
| 契约 | `grep -c "IDEMPOTENCY_CONFLICT" docs/api/contract-v1.md` | 4 行/4 次 |

## §7 风险登记

| ID | 风险 | 缓解/触发 |
|---|---|---|
| R-1 | connecting 60s 阈值误杀慢打洞 | 阈值 const 集中+注释裁决依据；relay_verifying 独立态不承担；U-C-02 真引擎接入后复评 |
| R-2 | 身份双源（新 Rust identity.json vs 旧 TS localStorage） | 本单元不动旧源；invoke.ts 注释锚「全迁=U-C-03」 |
| R-3 | Idempotency Redis 单点（重启丢快照→重放变重处理） | 私人工具知情接受，evidence 注记；不引第二存储面 |
| R-4 | src-tauri cargo test 本机首跑不可行 | T0 步骤 3-4 先行实证；失败升级编排者 |
| R-5 | 本机 KI-018 干扰真链 TLS | rustls TLS1.3 预期免疫 1.2 掐断；失败如实记录+判据移交 U-C-03/U-R-04+升级裁定，禁伪造 |
| R-6 | ed25519-dalek 2.2/rand 0.8 解析失败 | T0 步骤 2 既定降级路径（2.1），仍败升级 |
| R-7 | 集成面 CI 首跑炸（Redis 语义/SQL） | T0 早跑基线+T5 复跑取证（U-M2-06 教训） |
| R-8 | Tauri 事件权限被拒（capabilities 空） | T8 步骤 5/T9 步骤 5 内建 fallback（core:event:default） |

## §8 技能消费裁定（工序 4 彩排映射回写，2026-09-26）

| 任务 | 路由命中 | 预绑定技能 | 裁定 |
|---|---|---|---|
| T0 | 无（操作×机械） | 裸跑 | 钉版+build+CI 早跑零设计判断；失败走 R-4/R-6 升级 |
| T1 | golang-patterns / golang-testing / TDD | 三者绑定；**明确不绑 redis-patterns** | 彩排实证 ratelimit store=PG（ratelimit.go:112），routing.yaml 该条 reason「限流计数落 Redis」与仓库事实不符，绑定会误导 |
| T2 | golang-patterns / golang-testing / TDD | 三者绑定 | Sweep 第四桶镜像既有 Go 结构 + state 机单测；无 Redis 面 |
| T3 | redis-patterns / golang-patterns / golang-testing / TDD / contract-first | 五者绑定 | SET NX EX 原子门+key 设计正命中 redis-patterns；三端点统一执法形状命中 contract-first |
| T4 | golang-testing / api-design / golang-patterns / TDD | 四者绑定 | 边界三用例=表驱动；请求校验设计=api-design 关键词逐字 |
| T5 | contract-first / api-design | 两者绑定 | v1.1→v1.2 字段演化核对+版本化策略两条路由关键词逐字命中；逐字纪律由规则 A 承担 |
| T6 | rust-patterns / rust-testing / TDD | 三者绑定 | 身份模块=纯 Rust+回环/损坏分支单测 |
| T7 | rust-patterns / rust-testing / TDD / contract-first | 四者绑定 | 命令层+手卷 HTTP 应答器 async 测试；契约 §3 /devices 行镜像防漂移 |
| T8 | rust-patterns / rust-testing / TDD / contract-first | 四者绑定 | WS 鉴权帧/心跳/重连建模+tokio async 测试；首帧两端一致核对 |
| T9 | contract-first（仅类型对照面） | 单绑；**明确不绑 react-testing** | 仓库无 test runner（package.json 实证），绑 react-testing 会诱导越界引入 vitest/RTL |
| T10 | verification-before-completion / code-review | 两者绑定 | 收口=取证断言全量跑+单元 diff 双轴评审，visible 路由逐字命中 |
| 全局 | systematic-debugging | GC8 FAIL 分诊默认消费点 | 任一断言 FAIL 先四阶段根因再改，防症状补丁 |

## §9 执行期勘误（空表头）

| 日期 | 任务 | 原文 | 更正 | 依据 |
|---|---|---|---|---|
| 2026-09-26 | T1 | plan 未提及 devices.go :209 旧注释「401/429 的挑战不计数」 | 翻正该注释（与本修矛盾，留着即注释撒谎） | coder T1 报告；commit ea62b03 |
| 2026-09-26 | T2 | 步骤 4「补一条单测钉 connecting→failed 边」 | 零新代码——既有 state_test.go:30 表行已是该边钉子（TestCanAllTransitions+闭世界核查） | coder T2 报告；commit 00753e9 |
| 2026-09-26 | T3 | commit 路径未列 server/cmd/server/main.go | 含 main.go（IdemStore 生产装配——不装配则契约「强制执法」为空话；plan「以实际为准」覆盖） | coder T3 报告；commit a02d580 |
| 2026-09-26 | T3 | 单测 ≥7 | 实交 10 条（超配 PathInKey/BodyTooLarge/RecorderCapture 三负向） | coder T3 报告 |
| 2026-09-26 | T4 | 三用例本地可跑隐含 | 落集成文件（「非 400 进入后续语义」需真栈 DB）；本地证据由哨兵单测承担 | coder T4 报告；commit f3a9f21 |
| 2026-09-26 | T3/T10 | plan 验证面无 gofmt/lint 本地闸 | 执行期两连炸后收口：errcheck（bd58f63）+gofmt（19a18e0）；教训=本地 Go 验证须含 `gofmt -l .`=0，后续单元写进模板 | CI 36233281738/36233795215 红 |
| 2026-09-26 | CI | plan 未授权 workflow 改动 | server-ci.yml integration 加 `-p 1` 包级串行——杀跨包共享库 Sweep 竞态（httpapi sweeper fakeClock base=time.Now() 迁移 session itNow 固件） | CI 36234430027 TestSweepBuckets 实证；commit 59d1948 |
| 2026-09-26 | T5 | 证据措辞「U-C-01+CI run」/KI「处置列」 | peer_device_id 行据实引 U-M2-08（实际落契方）；KI 关闭注按表实际列结构（重访触发列+KI-019 判例）落位 | coder T5 报告；commit f09c57a |
| 2026-09-26 | T7 | plan 未钉本地（非 HTTP）错误码 | 增 IDENTITY_CORRUPT/IDENTITY_MISSING 本地态码（C-10 损坏显式报错语义需要可辨识前端码；契约码仍全部来自服务端信封） | coder T7 报告；commit e198441 |
| 2026-09-26 | T8 | plan 未提及 WS 地址派生 | 增 ws_url 派生（https→wss/http→ws/无 scheme fail-closed）+run_with_ws 测试双入口（challenge/WS 测试服不同端口）；生产语义不变 | coder T8 报告；commit 7fec591 |
| 2026-09-26 | T8 | 测试④初版断言过严 | GC8 分诊=实现正确（基线+防御双 offline 拍幂等），修测试断言为「全程无 online 且末态 offline」；plan 断言原样满足 | coder T8 报告 |
| 2026-09-26 | T9 | 步骤 2「动作=registerDevice→presenceStart」 | Onboarding 改 isTauri() 双源分流（Tauri 壳内新链；浏览器保既有 ensureDevice+D-23/C1 origin 流程）——硬改会破 dev/demo 文档化修正面；R-2 双源锚落 invoke.ts 与 Onboarding 两处 | coder T9 报告；commit 901f844 |
| 2026-09-26 | T9 | format:check 红则全局 format | 仅 format 本任务两新文件——红面含 ws.ts/AwaitingConsentDialog.tsx 两**既有**不达标文件，全局 format 会卷入任务外 diff；既有面登记待办（U-C-02 或残余批） | coder T9 报告 |
| 2026-09-26 | T9/T10 | 步骤 5 tauri dev 手动冒烟 | 不跑（编排者 Ruling）：WebView2 对 OS 合成输入全失效（learnings 2026-09-25 §3），自动化交互证据价值低；真链判据由 live_smoke 内核层承担；R-8 事件权限 fallback 移交 U-C-03 联调 | learnings 实证；禁伪造通过原则 |
| 2026-09-26 | T10 | 真链冒烟判据（60s 在线+404 语义） | **BLOCKED-ENV**：rustls 客户端被本网络行为级过滤（同形两连败 0.33s/0.16s 连接层断，同时刻 openssl=200）——KI-018 机制收窄为 ClientHello 指纹键控，登记 KI-018b；判据移交 U-C-03/U-R-04 换网档执行 | live_smoke 两跑实录；openssl 对照；caddy 零痕迹 |
| 2026-09-26 | T9 | Onboarding 探测先行于 isTauri() 分流（plan 未覆盖该既有探测面） | 阶段 5 独立审查 P1：壳内 webview 跨源+服务端零 CORS 头→探测必挂→invoke 链 UI 不可达；修复=保序翻转（isTauri() 提为 try 首语句，探测沉浏览器分支，壳内可达性=registerDevice 内核自检） | 审查报告；commit 0dd1f1f |
| 2026-09-26 | T7/T8 | status→code 兜底表二处重复（违 C-4 集中一处） | 阶段 5 独立审查 P3：commands::to_cmd_error 提 pub(crate) 单源（信封解包一并收拢），presence.rs 内联表整删 | 审查报告；commit 0dd1f1f |
