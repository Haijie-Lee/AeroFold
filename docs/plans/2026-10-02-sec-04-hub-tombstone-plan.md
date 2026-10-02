# SEC-04 中继 hub 状态机补丁 plan（2026-10-02）

> campaign 程序 sec-ui-hardening 单元 SEC-04 ｜ caliber ML 级 ｜ 引擎路径 = coding-forge
> 发现档案 = docs/reports/2026-10-01-deep-audit-findings.md §一 SEC-S6（Low-Medium）/S5 后半
> 触碰面 = server/internal/relay/（数据面铁律面，program charter 显式授权）

## 对齐快照

### 目标重推
①S6：teardown 对 TOMBSTONE 态会话早退（hub.go:602-605 只放行 WAIT_PEER/RELAYED）——半程重挂腿再断时：该腿不置 dead、slot 不清 → 同 role 重挂恒 4005 SLOT_CONFLICT；僵尸腿参与 attach 双腿判据（hub.go:374-376 `host!=nil&&guest!=nil&&!dead`）→ 对端重挂被假判入 RELAYED。窗口 ≤ResumeGrace 60s 有界（复核降级），但语义错误可测定。②S5 后半：pairWaits（hub.go:227 `map[string][]chan struct{}`）无 per-sid 上限——同 sid 票重放可在 GuestPairWait 窗内无限造停靠 goroutine。修 = teardown TOMBSTONE 分支路由 expireTombstone 即刻 GC + pairWaits per-sid 上限 + 回归用例。

### 道层条款
- 价值排序：状态机语义正确 > 停靠面封顶 > 既有并发不变量零破坏（P0-1/P0-2/G5 尾块序）。
- 不可妥协项：teardown 幂等语义（状态迁移锁内判一次）；不持锁写 conn（P0-2）；expireTombstone 幂等（state 判定）；既有 hub 测试全绿。
- 失败的形状：正常 TOMBSTONE 重挂到齐回 RELAYED 被误杀；grace 窗内对端重挂被提前 GC；pairWaits 上限误伤正常竞速（≤2）。

### 开放决策点（阶段 1 折叠：自主授权 + 方案唯一 + 可逆）
- D1 S6 修法 = **teardown 锁内判定 stateTombstone → 解锁后路由 expireTombstone**（锁内只判不标；非在 teardown 内复制收尾逻辑）：TOMBSTONE 至多一条活腿（双腿到齐即回 RELAYED，hub.go:373-377），活腿断即全员亡 → expireTombstone 既有收尾（dead 置位/stateGone/在途腿 4002/removeSession/finalizeLegs）语义恰合；锁序与 Attach:323 同构（锁内标记锁外触发）。metrics 不重复计（expireTombstone 头注：进 TOMBSTONE 时已计）。
- D2 pairWaits 上限 = **`maxPairWaitsPerSID = 4`**（正常面=同票竞速 ≤2；恶意重放面封顶）：超限即时 return nil（持有 mu 返回——waitSessionLocked 契约 = 返回时持锁，调用方 nil 分支解锁收 SessionExpired）与超时同路径零新关码。
- D3 consumeAttach 计数点（S5 前半）**不在本单元**（title 划界 S5 后半；计数点移动涉票据语义复核，留 SEC-05 域或独立批）。

### 挂起项（带触发器）
- S5 前半 per-IP/per-sid 并发闸（/pair 端点层）——title 未含；触发器=SEC-05 收口后评估或独立小单元。

### 前提清单（选材出处，全部亲核 2026-10-02）
- hub.go:602-605 teardown 早退分支；:373-377 TOMBSTONE attach 双腿判据；:769-781 graceWatch→expireTombstone；:782-815 expireTombstone 全文（dead 置位/GONE/在途腿 4002/防御收编对齐）；:227/245 pairWaits 声明与初始化；:504-540 waitSessionLocked（返回时持 mu 契约——:511 解锁、:527 重锁、:540 return 持锁）。
- teardown 调用面七个行号（:420/:825/:985/:989/:998/:1025/:1129）——其中 :420/:825 为 Gone 型（TOMBSTONE 态不可达），TOMBSTONE 态可达七路：腿断连四路（clean/peerGone/creditOverflow/keepaliveTimeout）+ pump 域两路（peerGone/slowConsumer）+ **read 泵收 4002 后再入的陪葬路径（:996-999 邻域，R1 判别量的存在根因——旧腿 dead=true 早退保 grace）**。
- 测试基建（hub_test.go 全部实名，现场零发明）：newHubFixture(nil)/fx.pair(t,sid,maxAttach)→(hostConn,guestConn)/fx.attach/fx.ticket(t,sid,role,maxAttach)/fx.met.activeCount()/fx.sessionCount()/fx.clk.Advance/schedWait（waitFor 时限常量）/testSID(n)/CodeSessionExpired=4003/res.OK（:746-813 用例 7/8/9 模板，:813 用例 9 即 fx.ticket+res.OK+awaitClose 全链形态）。
- learnings：u-m2-08（计数判据/无锚括注）；P0-1/P0-2 并发不变量注释锚（hub.go:340/:391-396）。

## Global Constraints

- G1 触碰面白名单：`server/internal/relay/hub.go`、`server/internal/relay/hub_test.go`、`docs/plans/本plan`。**仅 relay 包内**（charter 授权面）。
- G2 TDD：两修复各先 RED（现状 bug 可测定——S6 用例现状必红：重挂腿再断后 sessionCount 应 0 却为 1；pairWaits 用例现状第 5 guest 停靠不即时返回）。
- G3 每修复一 commit（恰两个 c1/c2 + 回归用例随各自 commit），显式路径暂存。
- G4 零新增依赖。
- G5 不变量保真：P0-1（Done 非 nil）/P0-2（不持锁写 conn）/teardown·expireTombstone 幂等/G5 尾块序——diff 内不得出现绕过注释锚的写 conn 路径。
- G6 gofmt 即时。

## Review Focus（≤5）

1. **正常重挂零误杀**：用例 7（既有）必须全绿——grace 内单腿重挂仍 TOMBSTONE、双腿到齐回 RELAYED、新管道可搬运（D1 修复不得触碰 Attach 路径语义）。
2. **判别与锁序**：TOMBSTONE 分支 passive（cause.dead=true 陪葬）早退保 grace 窗——用例 7/9 零回归即证；非 passive 在锁外调 expireTombstone（与 Attach:321-324 同构）；不得持 s.mu/h.mu 进入（expireTombstone 自取 s.mu）。
3. **pairWaits 契约保真**：上限分支 return nil 时持有 hub.mu（函数返回时持锁契约不破）；自摘/晚到信号路径零改动。
4. **metrics 不重复**：TOMBSTONE 即刻 GC 不重复 SessionActiveDelta/SessionClosed（expireTombstone 头注口径）。
5. **假腿 RELAYED 用例覆盖**：断→重挂→再断→对端重挂——修复后对端收 4003 SessionExpired（非假 RELAYED）。

## 契约矩阵

| 契约 | 定义点 | 消费点 | 形态 |
|---|---|---|---|
| teardown 锁内 TOMBSTONE 早退分支 → 锁外 expireTombstone | hub.go:602 前 | 腿断连六调用点 | 分支改体 |
| `const maxPairWaitsPerSID = 4` + waitSessionLocked 超限即时 nil | hub.go:227 邻域/:511 | Attach guest-first 停靠 | 常量+前置检查 |
| 回归用例：重挂腿再断→即刻 GC+三挂 4003 / pairWaits 第 5 guest 即时拒 | hub_test.go 用例 7 邻域 | — | 两新测试 |

## 任务块

### T1：S6——teardown TOMBSTONE 分支路由 expireTombstone

画像: 性质=修bug; 难度=集成; 领域词=[teardown, TOMBSTONE, expireTombstone, 状态机]
技能消费: test-driven-development + flash-model-code-discipline

**步骤**

1. **RED 测试**（hub_test.go 用例 7 后追加，形态对齐既有模板）：

```go
// 用例 7b（SEC-04/S6）：半程重挂腿再断——旧码 teardown 对 TOMBSTONE 早退（不置
// dead/不清 slot）：会话滞留满 grace、同 role 重挂恒 4005。修复语义：TOMBSTONE
// 至多一条活腿，断即全员亡 → 即刻 GC；后续重挂按未知 sid 收 4003（客户端重取票）。
func TestHubTombstoneReattachedLegBreakImmediateGC(t *testing.T) {
	fx := newHubFixture(nil)
	sid := testSID(71)
	hc, _ := fx.pair(t, sid, 8)

	hc.injectErr(errors.New("boom"))
	waitFor(t, schedWait, func() bool { return fx.met.activeCount() == 0 })
	if fx.sessionCount() != 1 {
		t.Fatal("应先进 TOMBSTONE")
	}

	// host 半程重挂（仍 TOMBSTONE 等对腿）
	hc2 := newFakeConn("host2")
	fx.attach(t, sid, relayticket.RoleHost, 8, hc2)

	// 重挂腿再断（grace 未到——fake clock 不推进）→ 修复后期望即刻 GC
	hc2.injectErr(errors.New("boom2"))
	waitFor(t, schedWait, func() bool { return fx.sessionCount() == 0 })

	// 同票三挂（裁定 R1：guest 角色——host-first 对未知 sid 无条件 newSession（:316-318
	// §3.3 设计），4003 未知会话路径仅 guest 可达）：guest 停靠 GuestPairWait 窗，
	// fake clock 须 Advance 放行
	gc3 := newFakeConn("guest3")
	done := make(chan bool, 1)
	go func() {
		res := fx.hub.Attach(fx.ticket(t, sid, relayticket.RoleGuest, 8), gc3)
		done <- res.OK
	}()
	waitFor(t, schedWait, func() bool { return fx.pairWaitCount(sid) == 1 }) // 停靠就位再推钟（R2：fakeClock 迟到定时器锚，用例 2/3 :630/:658 同型）
	fx.clk.Advance(fx.hub.cfg.GuestPairWait)
	if ok := <-done; ok {
		t.Fatal("已 GC 会话 guest 重挂不应成功")
	}
	if rec := awaitClose(t, gc3, schedWait); rec.code != CodeSessionExpired {
		t.Fatalf("close code=%d，应为 4003 SESSION_EXPIRED（非 4005 僵尸 slot）", rec.code)
	}
}
```

   `cd server && go test ./internal/relay/ -run TestHubTombstoneReattachedLegBreak -count=1 2>&1 | tail -6` 期望 RED：`sessionCount` waitFor 超时（会话滞留 TOMBSTONE 不 GC）。**摘录进 ledger**。
2. **实现**（hub.go teardown 头部，:601 `s.mu.Lock()` 后、原早退分支前插）：

```go
	if s.state == stateTombstone {
		// SEC-S6（SEC-04）：半程重挂腿再断——旧早退分支不置 dead/不清 slot：同 role
		// 重挂恒 4005、僵尸腿骗 attach 双腿判据假入 RELAYED。判别（裁定 R1，实跑
		// 证伪无差别路由后立）：cause.dead=true = 原 teardown 已置死的旧腿陪葬收尾
		//（read 泵收 4002 后再入——grace 窗必须保住，用例 7 回归钉）；否则（新腿
		// 真断 dead=false / cause=nil 防御路径 :1025）= 活腿全员亡——路由
		// expireTombstone 即刻 GC。锁外触发（与 Attach:323 同序防锁序反转）；
		// metrics 已在进 TOMBSTONE 时计过。
		passive := cause != nil && cause.dead.Load()
		s.mu.Unlock()
		if !passive {
			h.expireTombstone(s)
		}
		return
	}
```

3. **GREEN + 回归**：`go test ./internal/relay/ -count=1 2>&1 | tail -3` 全绿（用例 7/8/9 零回归——Review Focus ①）。
4. **提交 c1**：`git add server/internal/relay/hub.go server/internal/relay/hub_test.go && git commit -m "fix(SEC-04): teardown 对 TOMBSTONE 路由 expireTombstone——半程重挂腿断即全员亡即刻 GC（闭 4005 僵尸 slot 与假 RELAYED 判据，SEC-S6）+ 回归用例 7b"`。

**验证期望**
- `go test ./internal/relay/ -run "TestHubTombstone|TestHubGraceTimeout|TestHubAttachExhausted" -count=1` 全绿；
- `grep -n "SEC-S6" server/internal/relay/hub.go` 恰 1 行（teardown 新分支注释锚；无基线歧义的定性锚）。

### T2：S5 后半——pairWaits per-sid 上限

画像: 性质=新增; 难度=集成; 领域词=[pairWaits, 停靠上限, 票重放]
技能消费: test-driven-development + flash-model-code-discipline

**步骤**

1. **RED 测试**（hub_test.go 追加）：

```go
// 用例 7c（SEC-04/S5 后半）：pairWaits per-sid 上限 4——同 sid 第 5 个 guest
// 停靠请求即时按未知 sid 处置（不付 GuestPairWait 整窗停靠）；fake clock 不推进
// 区分「即时」与「窗口超时」。
func TestHubPairWaitsPerSID_cap(t *testing.T) {
	fx := newHubFixture(nil)
	sid := testSID(72) // 无 host：guest-first 停靠
	for i := 0; i < 4; i++ {
		go func() {
			c := newFakeConn("guest-park")
			fx.hub.Attach(fx.ticket(t, sid, relayticket.RoleGuest, 4), c)
		}()
	}
	// 等四个停靠落位（无会话可查——以 waiter 数稳定为准：轮询 hub 内部不破封装，
	// 改用第 5 个的即时性反证：fake clock 不推进时窗口永不超时，立即返回必为上限路径
	waitFor(t, schedWait, func() bool {
		fx.hub.mu.Lock()
		n := len(fx.hub.pairWaits[sid])
		fx.hub.mu.Unlock()
		return n == 4
	})
	c5 := newFakeConn("guest5")
	done := make(chan attachRec, 1) // 现场以 fx 既有 attach 返回/close 形态实录改写本行
	go func() {
		res := fx.hub.Attach(fx.ticket(t, sid, relayticket.RoleGuest, 4), c5)
		done <- attachRec{ok: res.OK}
	}()
	select {
	case r := <-done:
		if r.ok {
			t.Fatal("超限停靠不应成功挂腿")
		}
	case <-time.After(2 * time.Second):
		t.Fatal("第 5 个停靠即时返回超时——上限路径未生效（现码停靠整窗）")
	}
	if rec := awaitClose(t, c5, schedWait); rec.code != CodeSessionExpired {
		t.Fatalf("close code=%d，应为 4003（超限与超时同路径）", rec.code)
	}
	// 清场：推进 GuestPairWait 释放前四个停靠 goroutine
	fx.clk.Advance(fx.hub.cfg.GuestPairWait)
}
```

   注：`attachRec` 为示意——现场以 hub_test.go 既有类型/辅助实名改写（禁留示意类型进 commit）；`time` import 已在。
   `go test ./internal/relay/ -run TestHubPairWaitsPerSID -count=1` 期望 RED：`2s 超时——上限路径未生效`。**摘录进 ledger**。
2. **实现**（hub.go）：常量放 pairWaits 声明邻域 + waitSessionLocked 挂牌前检查：

```go
// maxPairWaitsPerSID SEC-S5 后半（SEC-04）：guest-first 停靠 per-sid 上限——同 sid
// 票重放可无限造停靠 goroutine（GuestPairWait 窗内）；正常面（同票竞速）≤2，4 即封顶。
// 超限即时按未知 sid 处置（与窗口超时同路径零新关码）。
const maxPairWaitsPerSID = 4
```

```go
func (h *Hub) waitSessionLocked(sid string) *session {
	h.mu.Unlock()
	wt := h.cfg.Clock.NewTimer(h.cfg.GuestPairWait)
	ch := make(chan struct{}, 1)
	h.mu.Lock()
	if len(h.pairWaits[sid]) >= maxPairWaitsPerSID {
		wt.Stop()
		h.mu.Unlock() // 返回时持锁契约：此处即时路径改走「不持锁返回 nil」需调用方适配——见下注
		return nil
	}
	h.pairWaits[sid] = append(h.pairWaits[sid], ch)
	...
```

   **落地注意（编排者预核）**：waitSessionLocked 返回时持 mu 契约下，即时拒路径有两种形态——(a) `return h.sessions[sid]`（持锁、自然 nil——超限时 sessions 无此 sid 恒 nil）保持契约统一但少一次查表语义；(b) 上例显式解锁+return nil 会破坏调用方随后 `h.mu.Unlock()` 双解。**采 (a)**：超限分支仅 `wt.Stop()` 后落到函数尾 `return h.sessions[sid]`（nil）——不新增解锁点、契约零改。实现时以 (a) 形态落码，上面代码块仅示位置与判定。
3. **GREEN + 回归**：`go test ./internal/relay/ -count=1 2>&1 | tail -3` 全绿。
4. **提交 c2**：`git add server/internal/relay/hub.go server/internal/relay/hub_test.go && git commit -m "fix(SEC-04): pairWaits per-sid 上限 4——同 sid 票重放停靠面封顶（SEC-S5 后半）+ 用例 7c"`。

**验证期望**
- `go test ./internal/relay/ -count=1` 全绿；
- `grep -n "maxPairWaitsPerSID" server/internal/relay/hub.go | wc -l` ≥2。

## 单元收口验证

0. 开工前置：`git rev-parse HEAD` 实跑记 BASE 进 ledger（=.caliber/exec/2026-10-02-sec-04-hub-tombstone-plan/progress.md；摘录格式=命令全文+尾部输出原样）；直提 main（SEC-01/02/03 同款 Ruling：charter+DAG 批准+自主授权）；基线 `cd server && go test ./internal/relay/ -count=1` 先绿。
1. `cd server && go vet ./... && go test ./... -count=1`：FAIL=0（relay 包全绿含两新用例）。
2. `gofmt -l server/internal/relay/` 空。
3. `git diff --stat "$BASE"..HEAD` ⊆ G1。
4. gate 证据 `.campaign/evidence/sec-ui-hardening/s04-hub-tombstone.md`（目录已在，幂等 mkdir 无妨；**不入 git——G1 只约束代码面，证据文件=流程产物豁免，前四单元同例**）：两 RED 摘录（命令+尾部输出原样）、GREEN、commits、S5 前半挂起声明。

## 风险登记

| # | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|
| R1 | TOMBSTONE 即刻 GC 误杀 grace 内对端重挂 | 对端须重取票（多一跳）非断服 | 可逆 | 防：用例 7 既有路径零回归 + 即刻 GC 仅在「活腿断」后（对端重挂不触 teardown） |
| R2 | expireTombstone 锁序反转 | 死锁 | 可逆 | 防：锁外调用（Attach:323 同构）；代码审读钉 |
| R3 | pairWaits 上限误伤正常竞速 | 高并发同票双发被拒 | 可逆 | 上限 4 ≫ 正常 2；拒路径与超时同语义（客户端重取票） |
| R4 | 即时拒路径破持锁契约 | 双解锁 panic | 可逆 | 采形态 (a) 落地（预核钉死） |
| R5 | 测试 goroutine 泄漏（停靠未清场） | goleak/CI 慢 | 可逆 | 用例尾 Advance(GuestPairWait) 释放 |

## 技能消费裁定（工序 4 彩排后编排者回写，2026-10-02）

彩排回收检查：Phase 1 零组件名泄漏 ✓；覆盖 T1/T2+收口 ✓；description 摘录 ✓；弃用席零 ✓；席位在场 ✓。有效发现 7 项全处置（六处/7 行号计数勘正/grep 期望改定性锚/G1 证据文件豁免句/D1 措辞/测试基建实名清单补全/BASE 捕获与摘录格式展开/裁定回写归属）。

| 组件 | 裁定 | 适用面 | 理由 |
|---|---|---|---|
| test-driven-development | 采用 | T1/T2 RED 判据钉（fails because feature missing；示意件先消编译错） | Iron Law + Verify RED |
| flash-model-code-discipline | 采用 | T1/T2 编辑（纪律1 嵌套读±20/纪律3 expireTombstone 与形态(a) 前提实读核验/纪律4/5/6）+ 收口 BASE 空白基线 | 全量注入 |
| verification-before-completion | 采用 | GREEN/回归/commit 前/收口闸/gate 证据 | evidence before assertions |
| executing-plans | 采用（部分） | 逐任务执行协议 | worktree/禁 main 被直提 Ruling 取代 |
| code-review | 采用（收口） | BASE..HEAD 双轴（Spec=本 plan G/矩阵/Review Focus） | fixed point=BASE |
| security-review | 不消费 | — | §7 端点层限流与 G1 限定 relay 包内封顶零交集；S5 前半已划界挂起 |
