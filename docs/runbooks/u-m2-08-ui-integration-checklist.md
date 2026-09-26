# U-M2-08 UI 线集成 checklist（aerofold-ui 交付 · 2026-09-25）

> 消费方：M2 线 U-M2-08「真链路集成与演示闭环」。本清单 = UI 线交付物索引 + 集成接缝 + 待清算假设。
> 交付 tag = `aerofold-ui/u04-delivery`（即 U-M2-08 外部门）；证据原文在 UI worktree `.campaign/evidence/ui/`（本清单为其索引与持久副本）。

## 1. 交付物清单（全部已过各自单元门）

| 交付物 | 位置 | 验证命令 / 证据 |
|---|---|---|
| Tauri 2 壳 + 三屏（hifi 高保真还原） | `client/` | `cd client && npm run build && npm run lint`；壳启动实录 `evidence/ui/u01-shell-three-screens.md` |
| Mock 服务端（发送端 REST/WS 子集） | `client-mock/` | `cd client-mock && go test -race ./...`；起服 `cd client-mock && go run .`（默认 127.0.0.1:8091，env MOCK_ADDR） |
| 契约对账门（可复跑） | `client-mock/internal/reconcile/` | `(cd client-mock && MOCK_RECONCILE_OUT=<out> go test ./internal/reconcile -run TestContractReconcile)`；终版 `evidence/ui/u04-contract-reconcile-final.md`（REST 30=IMPL 14/EXCL 16；WS 31=IMPL 21/EXCL 10；MISSING=0） |
| 全链路交互（拖拽/进度/降级确认） | `client/src/{lib,state,screens,components/session,demo}` | 演示：起 mock+`npm run dev` 后 `?demo=1`（happy）/`?demo=2`（降级确认）/`?demo=3`（负路径）；API 侧 `node client/e2e/flow.mjs` |
| 演示录屏 | `evidence/ui/u04-demo-recording.mp4`（110s）+ u03 同款 150s | 已目检 DONE×3 |
| 契约漂移台账 | `docs/api/DRIFT-LOG.md`（快照 `evidence/ui/u04-drift-log-full-list.md`，2 条均 open） | 见 §4 清算清单 |

## 2. 集成接缝（真链路替换点）

1. **Mock → 真服务端**：前端 REST/WS 全走相对路径 `/api/v1/*`（vite proxy → 127.0.0.1:8091）。真链路 = 把 proxy target 换成真实网关或走生产同源；WS 首帧 Ed25519 鉴权与契约一致，前端已按真语义实现（`client/src/lib/api/{rest,ws}.ts`）。
2. **`/__mock/*` 控制面下线**：`setReceiverOnline/runScenario/consent` 三封装是 dev 接缝——真链路中 receiver online 由真实对端产生、场景由真实引擎产生、**降级确认应改为 Tauri command 进本地引擎**（`client/src/lib/api/rest.ts` 的 consent 封装即替换点；AwaitingConsentDialog 不变）。
3. **WS Origin 白名单**：`client-mock/internal/api/ws.go` OriginPatterns 放行 `localhost:5173/127.0.0.1:5173`（dev）。生产服务端须按同思路显式配置或收紧（见代码注释锚「生产收紧见 U-M2-08」）。
4. **设备身份自愈**：前端 401/4401 自动清档重注册（`rest.ts forgetDevice` 路径）——生产 token 过期换新走同一路径（契约 TICKET_EXPIRED 语义），接入时复核。
5. **demo 模式**：`?demo=N` 动态 import，主 bundle 不含；生产构建可留（URL 触发才激活）或按需裁剪。

## 3. UI 线简化假设（U-M2-08 必须清算）

1. **不透明 token 非 JWT**：mock 发 `mocktok-*`，前端按不透明 Bearer 处理——真 JWT（EdDSA/10min 过期/会话绑定）接入时前端零改动预期成立，需实测 TICKET_EXPIRED 401 → 自愈换新路径。
2. **【在途扩展】段**：mock 按契约 v1.0 快照实现 candidates/信令（U-M2-03 收账后的扩展未消化）——M2 线修订契约后 mock 与前端候选面需对齐更新。
3. **心跳不执法**：mock 不实现 15s/45s 心跳执法；前端无心跳逻辑——真链路按契约补。
4. **体检族缺席**：diag REST×3 + WS diag.*×6 在 mock 为声明式 EXCLUDED，UI 体检按钮置灰——接入体检时补 mock 或直连真服务端。
5. **进度/续传**：transfer.progress/resume.state 按契约事件消费；tus 降级数据面为引擎职责，UI 只渲染降级确认态。
6. **开关 a11y 语义缺席**：三端 af-switch ×33 为装饰 span（待命 10 / 接收设置 10 / 发送设置 9 / 云端 4；hifi 基线同样静态，保真不背锅）——接线时落 `role="switch"` + `aria-checked` + 键盘可操作。
7. **静态屏按钮接线**：全仓 62 个 `<Button` 中 57 个无 onClick（2026-09-26 标签级实测；含 SendScreen 1、SenderHistoryScreen 2 混排屏散数，8 纯静态屏占 54）——接收系/云端系屏无 mock 面，集成时按 FR 逐屏接线。
8. **onboarding「下一步」偏离**：2026-09-26 重建的引导层中「下一步：连接服务器 →」（hifi 死按钮）接本地角色切换（`Onboarding.onPick` → setEnd）；步骤 2/3 仅指示器无面板——集成时替换为真实连接服务器流程。

## 4. DRIFT-LOG 待主线裁定（2 条，均 open）

| # | 锚点 | 摘要 |
|---|---|---|
| 1 | §3.6/§4.2 | 主线自登：U-M2-03 在途扩展，出仓快照带【在途扩展】标注——M2-03 收账后修订契约并关闭 |
| 2 | §4.2 | UI 发现：叙述「30 事件」vs 表 31 行——以表为准，需契约修订时顺手修正叙述 |

## 5. 汇合验证起点（建议顺序）

1. `git fetch --tags && git checkout aerofold-ui/u04-delivery`（或合入 M2 主干后按 tag 对照）。
2. 起真服务端 + `cd client && npm run tauri dev` → 走发送屏真实配对（密钥/在线/文件门控）。
3. 契约 delta：对照 `evidence/ui/u04-contract-reconcile-final.md` 的 EXCLUDED 理由逐条确认真服务端覆盖面。
4. 本清单 §2/§3 逐项替换与清算，完成后在 U-M2-08 result 引用本文件。

—— aerofold-ui 程序 U-UI-04 交付（编排者 + 独立审查会签见 `.campaign/program/U-UI-04-result.md`）

## §6 U-M2-08 清算记录（T8b 落档）

> 权威 = 上文 §3 编号 1-8；处置逐行对账（已清算 1/2/3/8，移交 4/5/6/7）。

| 假设 | 处置(已清算/移交) | 落点或触发器 |
|---|---|---|
| 1 不透明 token 非 JWT | 已清算 | 前端按不透明 Bearer 消费零改动成立；token JWT 自愈验证留 T9 |
| 2 【在途扩展】段 | 已清算 | 候选/信令在途扩展对齐 → T2 |
| 3 心跳不执法 | 已清算 | 15s 应用层心跳已落（client/src/lib/api/ws.ts）→ T8a |
| 4 体检族缺席 | 移交 | M3+；KI-020 顺带验证在 T9 |
| 5 进度/续传 | 移交 | 引擎程序（tus 降级数据面为引擎职责，UI 只渲染降级确认态） |
| 6 开关 a11y 语义缺席 | 移交 | T8c（role="switch" + aria-checked + 键盘可操作） |
| 7 静态屏按钮接线 | 移交 | 静态屏 57 → M3 接收端（按 FR 逐屏接线） |
| 8 onboarding「下一步」偏离 | 已清算 | 真实连接服务器流程已落（Onboarding.tsx 两步流：地址→health 探测→设备注册）→ 本任务 T8b |
