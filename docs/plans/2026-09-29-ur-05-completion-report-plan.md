# UR-05 会话完成上报 plan（ML 级）

> 程序：ui-real-core Unit UR-05（用户裁定立项 2026-09-29）。背景 = 0.2.0 回归实证（sess_nBwPdde）：服务端状态机无通往 completed 的迁移路径、sessions.transferred_bytes 全库无更新方——传输成功而历史账面恒停 accepted/0B。
> 执行者须知：本 plan 自包含；服务端事实（状态机邻接表/Transition 模式/handler 判例）与客户端事实（session_accept 判例/recv 事件载荷）均已实读核实。

## §1 目标

新增 `POST /api/v1/sessions/{id}/completion`：当事方上报传输完成，服务端把会话从活态直迁 `completed` 并落 `transferred_bytes`/`ended_at`（幂等）；GUI 收端在 `session-done` 事件时自动上报，e2e 无头收端在收尾时上报；契约升 v1.4；merge 后按新 runbook 重部署生产。

## §2 现状锚点（已实读核实）

| 事实 | 位置 |
|---|---|
| 状态边邻接表（21 边闭集，无 X→completed 除 verifying） | `server/internal/session/state.go:53-65`；`Terminal()` :70-78 |
| Transition 单 from 模式（0 行→事务内重查定态：NotFound/Conflict 二分） | `server/internal/session/service.go:108-155`（判例照抄处） |
| recCols 14 列投影 | `service.go:41` |
| insertStateEvent(ctx, tx, id, from, to, reason, now) | service.go（sweepBucket 内有用法判例 :375-388） |
| accept handler 判例（receiver 专属、鉴权/限流面） | `server/internal/httpapi/sessions.go:210-285`；**响应形态判例 = getSessionHandler :196-207（newSessionResponse，10 字段）**；`newSessionResponse` :157；`partyOr404` :181 |
| 路由注册面 | `server/internal/httpapi/router.go`（accept/reject 行旁；grep `sessions/` 定位） |
| 校验错误面 | `writeError(w, r, code, "VALIDATION_FAILED", msg, nil)`（sessions.go 判例多处） |
| 客户端命令判例 | `client/src-tauri/src/commands.rs:576-625`（session_accept_core/壳：authed_post_json + resolve_identity_dir + rest::http_client 三行取件） |
| generate_handler 注册 | `client/src-tauri/src/lib.rs`（末项 `commands::pending_flash_set,` 补逗号续行，UR-03/04 判例） |
| invoke.ts 包装判例 | `client/src/lib/api/invoke.ts:515` sessionAccept |
| GUI 收端 session-done 臂 | `client/src/App.tsx:306`（RecvBridge case "session-done"，载荷 `{files_verified, bytes_total}`——invoke.ts:381）；serverBase 取法 `getServerBase()` |
| e2e 收端收敛点 | `client/src-tauri/examples/e2e.rs:1428/1447` 两个 run_recv 臂（relay/strict）→ 共同收敛至终报打印（:1509 前为插入点）；guest rest client + token 在作用域内（`guest.token`） |
| 契约 | `docs/api/contract-v1.md` 版本面（标题+blockquote 两处）；§3.6 会话端点表；§3.8 history |
| CI 面 | server/** → server-ci（gofmt+integration 真 PG）；client/** → client-smoke——**本单元双流水线都触发** |
| 部署 | `docs/runbooks/server-deploy.md`（merge 后编排者执行，本单元验收面含首次实战） |

## §3 设计决策（已裁定）

- **D1 双 party 可上报 + 语义幂等**：sender/receiver 皆可（partyOr404 门）；会话已 `completed` 再报 → 200 返回现记录，**零事件零改写**（ended_at 不动）。首个上报定账，重试/双端重报无副作用。
- **D2 状态边加 3 条**：`accepted→completed`、`connecting→completed`、`transferring→completed`（`verifying→completed` 已存在）。理由：完成上报是收端权威终态事实（C3），中间态是发送端路径簿记、纯中继会话可能从未报告过（回归实证 sess_nBwPdde 恒停 accepted）。`pending`（未确认）、`paused`（等恢复）、`awaiting_consent`、`relay_verifying` 及全部终态 → 不迁移。`state_test` 闭世界表同步钉死 3 新边（该测试即边表机检）。
- **D3 Service.Complete 新方法**（不复用单 from 的 Transition）：事务内 SELECT 定态 → 分支：
  - 态 ∈ {accepted, connecting, transferring, verifying} → 条件 UPDATE `SET state='completed', transferred_bytes=$2, ended_at=$3, last_activity_at=$3 WHERE session_id=$1 AND state=$from RETURNING recCols` + `insertStateEvent(from, completed, "completion_report")`；0 行 = 并发败者 → 事务内重查定态（NotFound / 已 completed=幂等返回 / 其余 ErrConflict，镜像 Transition :127-148 判例）。
  - 态 = completed → 幂等返回现记录（零事件）。
  - 其余态 → `ErrConflict`（handler 409 SESSION_STATE_CONFLICT，文案 "session state does not accept completion report"，:487 判例同形）。
  - `transferred_bytes` 负数在 handler 层 400 VALIDATION_FAILED 拦截（不入 service）。
- **D4 端点形态**：`POST /api/v1/sessions/{id}/completion`，body `{"transferred_bytes": <int64 ≥0>}`（必填整数，缺/负/非整数 400）；响应 200 = `newSessionResponse`（**10 字段**，与 GET /{id} 同形——历史端点下一轮询即见 completed）。不挂幂等键中间件（幂等在语义层，D1）。
- **D5 GUI 钩子挂 session-done 臂**：RecvBridge `case "session-done"`（App.tsx:306）内追加上报（`getServerBase()` + store sessionId + 载荷 `bytes_total`）；失败静默（catch 落 diagTrace 一行，不弹 UI——账本上报不构成用户交互面）。sessionId 空值跳过。
- **D6 e2e 收端钩子**：run_recv 成功返回后、终报打印前 POST completion（`guest.token` rest client）；POST 失败仅 `eprintln!("[e2e] completion report failed: {code}")` 警告行，**不改终报 schema/result**（跨机链判绿面不受部署时序影响）。
- **D7 契约 v1.4**：头部版本行 + §3.6 端点表加 completion 行 + §3.8 加一句「state=completed 由完成上报落定；transferred_bytes 为收端权威值」。
- **D8 部署为验收面**：merge 后编排者按 runbook 重部署生产（本单元 gate 后动作，evidence 补录冒烟行）。

## §4 任务分解

### T1 服务端（server/）

1. `internal/session/state.go`：edges 表三行改：
   - `StateAccepted: {StateConnecting: true, StateCompleted: true}`
   - `StateConnecting: {..., StateCompleted: true}`（加键）
   - `StateTransferring: {..., StateCompleted: true}`（加键）
   注释同步**三处**：:1 包 doc「23 条转移」→ 26、:56-57 计数句「21 条」→ 24（26 = 24 + 2 入口边）、闭世界注释补一句「+3 完成上报直迁边（UR-05 D2，非 SRS 边）」。
2. `internal/session/state_test.go`（**六处显式清单，漏一处必 Fatalf**）：
   - transitions 表加 3 行（accepted/connecting/transferring → completed），行注释标 `UR-05 D2（非 SRS 边——完成上报直迁）`；
   - :50 `len(transitions) != 23` → want **26**；
   - :62 `canCount != 21` → want **24**；
   - :82 `len(flat) != 21` → want **24**；
   - 文件头注释与 transitions 表注释「23 条转移逐字 SRS」改「23 条 SRS + 3 条 UR-05 完成上报边」。
3. `internal/session/service.go`：新增 `Complete` 方法（Transition 判例旁）：
```go
// Complete 落完成上报（UR-05）：活态（accepted/connecting/transferring/verifying）
// → completed + transferred_bytes/ended_at 同写 + 审计事件；幂等（已 completed 零
// 事件返回现记录）；其余态 ErrConflict。D3 逐字。
func (s *Service) Complete(ctx context.Context, sessionID string, transferredBytes int64, now time.Time) (Record, error) {
	tx, err := s.DB.Begin(ctx)
	if err != nil {
		return Record{}, err
	}
	defer func() { _ = tx.Rollback(ctx) }()

	rec, err := scanRecord(tx.QueryRow(ctx,
		`SELECT `+recCols+` FROM sessions WHERE session_id = $1`, sessionID))
	if errors.Is(err, pgx.ErrNoRows) {
		return Record{}, ErrNotFound
	}
	if err != nil {
		return Record{}, err
	}
	switch rec.State {
	case StateCompleted:
		return rec, nil // 幂等：零事件零改写
	case StateAccepted, StateConnecting, StateTransferring, StateVerifying:
		// 允许集，走下方条件 UPDATE
	default:
		return Record{}, fmt.Errorf("%w: session %s in state %q", ErrConflict, sessionID, rec.State)
	}
	newRec, err := scanRecord(tx.QueryRow(ctx,
		`UPDATE sessions SET state = $2, transferred_bytes = $3, ended_at = $4, last_activity_at = $4
		  WHERE session_id = $1 AND state = $5 RETURNING `+recCols,
		sessionID, StateCompleted, transferredBytes, now, rec.State))
	if errors.Is(err, pgx.ErrNoRows) {
		// 并发败者：重查定态（幂等/冲突/消失三分，镜像 Transition :127-148 判例）
		re, qErr := scanRecord(tx.QueryRow(ctx,
			`SELECT `+recCols+` FROM sessions WHERE session_id = $1`, sessionID))
		if errors.Is(qErr, pgx.ErrNoRows) {
			return Record{}, ErrNotFound
		}
		if qErr != nil {
			return Record{}, qErr
		}
		if re.State == StateCompleted {
			return re, nil
		}
		return Record{}, fmt.Errorf("%w: session %s no longer in state %q", ErrConflict, sessionID, rec.State)
	}
	if err != nil {
		return Record{}, err
	}
	if err := insertStateEvent(ctx, tx, sessionID, rec.State, StateCompleted, "completion_report", now); err != nil {
		return Record{}, err
	}
	if err := tx.Commit(ctx); err != nil {
		return Record{}, err
	}
	return newRec, nil // RETURNING 新行：state=completed/transferred_bytes/ended_at 已落（handler 响应面）
}
```
4. `internal/httpapi/sessions.go`：新增 `completeSessionHandler`：partyOr404 → 解 body 结构体 `struct{ TransferredBytes *int64 }`（json tag `transferred_bytes`；**指针形态**——decodeJSON 裸 Decode 无 DisallowUnknownFields，缺字段静默零值，nil 才能实现「缺字段 → 400」）→ nil 或 *ptr < 0 → 400 VALIDATION_FAILED "transferred_bytes must be a non-negative integer"（非整数如 1.5 由解码错误天然 400，无需另写）→ `d.Sessions.Complete(...)` → ErrNotFound 404 / ErrConflict 409 SESSION_STATE_CONFLICT（文案 "session state does not accept completion report"）→ 成功 200 `newSessionResponse`。**响应形态判例 = getSessionHandler :196-207（writeJSON + newSessionResponse），非 accept 的空对象 200**。
5. `internal/httpapi/router.go`：注册块 grep 关键词 `"/{id}/accept"` 定位（`sessions/` 只命中 Config 注释定位不到），同形态加 `r.Post("/{id}/completion", completeSessionHandler(d))`（中间件包裹形态照 accept/reject 行——裸挂，不进幂等键执法）。
6. 集成测试 `internal/httpapi/session_completion_integration_test.go`（新文件，文件头 `//go:build integration` + **`package httpapi_test`**——与 history_integration_test.go 同外部测试包，seedHistSession/registerAndGetToken helpers 直接可见；sessions_integration_test.go 是内部包 `httpapi`，勿照它写包头）：
   - happy：accepted 态会话 → receiver POST completion {transferred_bytes: 454} → 200，响应 state=completed/transferred_bytes=454/ended_at 非空；DB 直查（pool）一致。
   - 幂等：同会话再 POST（不同 bytes）→ 200，ended_at 不变，transfer_events 表该会话 completed 事件恰 1 行。
   - pending → 409 SESSION_STATE_CONFLICT；paused → 409；非当事方（第三设备）→ 404；transferred_bytes=-1 / 缺字段 → 400。
   - 发送端上报同权：sender POST 也 200（D1）。

### T2 客户端 GUI（client/）

1. `commands.rs`：`session_complete_core(client, dir, server, session_id, transferred_bytes: i64)`（照 session_accept_core :576 逐字形，POST body `{"transferred_bytes": n}`）+ `session_complete` 壳（三行取件判例）+ lib.rs 注册（末项补逗号续行）。
2. commands.rs tests：test_http 一应答 (200, session JSON)，断言 path 含 `/completion` 且 body 含 transferred_bytes（照 session_accept 测试判例形态；无既有 accept 测试则以 history_list_core 测试为形）。
3. `invoke.ts`：
```typescript
/** 会话完成上报（UR-05）：收端 session-done 时调用；幂等面在服务端。 */
export function sessionComplete(
  server: string,
  sessionId: string,
  transferredBytes: number,
): Promise<unknown> {
  return invoke<unknown>("session_complete", {
    server,
    sessionId,
    transferredBytes,
  });
}
```
4. `App.tsx` RecvBridge `case "session-done":`（:306）臂内追加（在该 case 既有 store 写入之后）：
```typescript
      if (isTauri()) {
        void (async () => {
          const sid = useSessionStore.getState().sessionId;
          if (!sid) return;
          try {
            const base = await getServerBase();
            await sessionComplete(base, sid, p.bytes_total);
          } catch (e) {
            diagTrace(`[completion] err=${e && typeof e === "object" && "code" in e ? String((e as { code: unknown }).code) : "UNKNOWN"}`);
          }
        })();
      }
```
   import 区补 **两项**：`sessionComplete` 与 `getServerBase`（后者 App.tsx 现未导入——invoke.ts:78 存在但消费面在他处；diagTrace/isTauri/useSessionStore 已在）。注：`p` 为该 case 的载荷绑定名（实为 onRecvEventPayload 函数内 case，非 RecvBridge 组件名），以实文件为准。

### T3 e2e 收端钩子（client/src-tauri/examples/e2e.rs）

**单源插入点 = `match recv_res` 的 `Ok(rep) =>` 臂内、`ok_report(...)` 调用之前**（:1460-1465；字节值只在 Ok 臂以 `rep.bytes_total` 存在，match 外无此值且 Err 臂不得上报——D6「成功路径必经」由此保证）：
```rust
        // UR-05 D6：完成上报（收端权威终态账本）；失败仅警告不污染终报
        if let Err(e) = rest.post_json::<serde_json::Value>(
            &format!("/api/v1/sessions/{session_id}/completion"),
            &serde_json::json!({ "transferred_bytes": rep.bytes_total }),
            Some(&guest.token),
        ) {
            eprintln!("[e2e] completion report failed: {}", rest_err_code(&e));
        }
```
   `post_json` **三参形态**（path, body, `Some(&guest.token)`）照 accept_session 判例（:653）逐字——e2e 的 rest 封装与 src-tauri RestClient 不同，token 是第三参非内建。变量名（recv_res/rep/rest/session_id/guest）以实文件为准核对后再落。

### T4 契约（docs/api/contract-v1.md）

1. 版本升面**四处**（UR-01/U-M2-06 判例）：`:1` 标题行 v1.3→v1.4；`:3` blockquote **新增** v1.4 行（`> 版本：v1.4（2026-09-29，UR-05 MINOR：§3.6 completion 端点首载）`，保留 v1.3 旧行）；文末修订注记区加 UR-05 条目；§6 追溯矩阵加 completion 行。
2. §3.6 端点表加行：`POST /{id}/completion | 完成上报（当事方皆可，幂等）：{"transferred_bytes": ≥0 整数} → 200 会话记录（同 GET 形）；活态（accepted/connecting/transferring/verifying）直迁 completed 并落 ended_at/transferred_bytes；pending/paused/awaiting_consent/relay_verifying 及终态 409 SESSION_STATE_CONFLICT；非当事方 404；body 缺/负/非整数 400`。
3. §3.8 history 表项补一句：`state=completed 由完成上报落定（UR-05），transferred_bytes 为上报权威值；其下历史账面为服务端已知态`。

### T5 部署（编排者，merge 后）

docs/runbooks/server-deploy.md 四步原样；evidence §4 补冒烟行 + 用户回归行。

## §5 验收矩阵

| # | 断言 | 方法 |
|---|---|---|
| A1 | Go 闸 | `cd server && gofmt -l .` 空 + `go vet ./...` 零出 + `go test ./internal/session/ ./internal/httpapi/` 单元面绿（GOCACHE=.gotmp/.gocache 纪律）；integration 真 PG 由 CI server-ci 跑 |
| A2 | Rust 闸 | `cd client/src-tauri && cargo fmt --check -p aerofold-ui && cargo clippy --all-targets -- -D warnings && cargo test`（CARGO_TARGET_DIR=.gotmp/rust-target+五代理剥离；磁盘先清） |
| A3 | TS 闸 | `cd client && npm run build` |
| A4 | 注册/路由机检 | `grep -n session_complete client/src-tauri/src/lib.rs`；`grep -rn completion server/internal/httpapi/router.go` |
| A5 | 新测试 | `go test ./internal/session/ -run 'TestCan' -v`（钉 3 新边+计数守卫）全 passed；`cargo test --lib session_complete` 1 passed；Complete 行为面（happy/幂等/409/404/400）由 CI server-ci integration 承接，本地无 PG 不跑 |
| A6 | 契约版本 | `grep -n "v1.4" docs/api/contract-v1.md` 命中头部 |

## §6 风险与对策

- **R1 状态边扩的闭世界连锁**（state_test 表驱动 + 任何 pinned 边数断言）→ T1 步骤 2 显式含 state_test 更新；A1 全测试面兜底。
- **R2 Complete 的返回行语义**（前置态行 vs 完成后行）→ T1 步骤 3 注明确锚：handler 响应必须反映 completed；实现以服务内风格收口，reviewer 复核。
- **R3 e2e 作用域臆测**（rest 封装/token 变量名）→ T3 注明以 e2e 文件内 accept 调用形态逐字改写，语义锚两条（成功必经/失败不污染终报）。
- **R4 RecvBridge 时序**（session-done 时 store.sessionId 可能已被清？）→ 锚：sessionId 仅取消臂清除，session-done 不清（SessionCard 完成态仍显示 sessionId 为证）；空值跳过保护已有。
- **R5 双端竞态重复上报**（GUI 收端 + e2e 收端不会同会话并存；但收端+发送端理论上双报）→ D1 幂等面 + D3 幂等测试钉死。
- **R6 生产重部署时序**（新客户端 0.2.0 对旧服务器发 completion → 404）→ 钩子 catch 静默 + diagTrace，零 UI 影响（部署立即跟上，D8）。

## §7 不做什么（边界）

- 不做发送端 GUI 上报钩子（收端权威已足，D1 双 party 许可是为幂等容错非双写面）。
- 不做 files 表逐文件对账/回填（sessions.transferred_bytes 单列即账本）。
- 不做失败上报（sweeps 已有 failed/expired 面）。
- 不动 relay-usage / resume-state 既有端点。
- 不做历史页「完成」列的 UI 改（state 原样 chip 显示，completed 自然出现）。

## §8 执行纪律

- 单 worktree 单分支 `ur-05-completion`（跨 server+client 双面）；coder 不 push、不 merge；G4/G6 显式路径 git add：`server/internal/session/state.go`、`server/internal/session/state_test.go`、`server/internal/session/service.go`、`server/internal/httpapi/sessions.go`、`server/internal/httpapi/router.go`、`server/internal/httpapi/session_completion_integration_test.go`、`client/src-tauri/src/commands.rs`、`client/src-tauri/src/lib.rs`、`client/src/lib/api/invoke.ts`、`client/src/App.tsx`、`client/src-tauri/examples/e2e.rs`、`docs/api/contract-v1.md`、本 plan 文件。.campaign/.caliber 不进 git。
- G3：测试假值 bytes 数字面；无凭据面。
- 提交信息 `feat(UR-05): …`；CI 双流水线（server-ci + client-smoke）都必须绿才算 CI 凭据。

## §9 回滚

`git revert <merge-sha>` + **按 runbook 重部署生产**（服务端面回滚必须跟随重部署，否则客户端钩子对旧端点 404——静默无害但账本缺失）。
