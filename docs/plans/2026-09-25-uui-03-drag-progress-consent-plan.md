# U-UI-03 拖拽/进度/降级确认全链路 — 实现 plan（ML 级，v2 彩排修复版）

> 程序：aerofold-ui ｜ 单元：U-UI-03 ｜ brief：`.campaign/program/U-UI-03-brief.md`（执行者开工前 Read 一遍）
> 契约权威 = `docs/api/contract-v1.md`（只读，与本文冲突以契约为准）；mock 行为真源 = `client-mock/internal/api/{devices,pair,sessions,ws,scenario}.go`（执行者按需 Read 对齐字段）。门 = 交互闭环演示录屏 + 对账门复跑。

## 对齐快照

- **目标重推**：把 U-UI-01 三屏骨架与 U-UI-02 mock 接成**可演示闭环**：拖拽→清单→配对→进度→降级确认（C8 知情三选）→完成；门证据 = `.campaign/evidence/ui/u03-demo-recording.mp4` + `u03-contract-reconcile-rerun.md`。
- **道层条款**：演示闭环优先；不写 `server/`、`crates/`、`wire/`；契约只读；每任务一 commit（G8）。失败形状 = 只接了 happy 路 / 降级链路不可演示 / 假绿。
- **方案选定记录**：①CORS 走 vite dev proxy **两条**（`/api` 含 WS 升级 ws:true + `/__mock`）——浏览器同源零 CORS。②设备身份 = 首访生成 Ed25519（WebCrypto）→ register → 存 localStorage `aerofold.device.v1` = `{device_id, token, privkey_b64, pubkey_b64, server_nonce}`；**server_nonce 由 register 响应一次性下发**（`client-mock/internal/api/devices.go`），长期存档，WS 每次连接用它签名。③WS 首帧签名 = `base64(Ed25519sign(priv, hexDecode(server_nonce)))`，**逐字对齐 `client-mock/internal/api/ws.go` 验签**（其读什么字节/什么编码，前端镜像）。④演示驱动 = 应用内 demo 模式（`?demo=N` 动态 import `src/demo/demoRun.ts`；页内合成 DataTransfer drop 与按钮点击走真实 handler）——依据 = `.campaign/program/U-UI-01-result.md` R8（OS 级合成输入对 WebView2 失效）。⑤中期 smoke **不触发**：实测 2026-09-25 origin/main=f355a9e，U-M2-03 未合 main——本行即「单元标题规则」要求的位置记录。
- **挂起项**：①「上线后自动提醒我」checkbox 纯组件 useState，不实现通知。②链路体检按钮保持置灰（diag REST 系 U-UI-02 声明式范围删除）。

## Global Constraints

1. 写入面 = `client/` + `.campaign/evidence/ui/`；`client-mock/` **禁改**（发现缺口记 result ruling，不私改）；契约/mocks 外不碰。
2. UI 只消费 mock 既有 IMPL 面（`client-mock/internal/reconcile/registry.go`）。
3. 色源只走 tokens 语义变量；会话状态渲染遵循本文「状态→UI 映射」；组件交互态（hover/focus-visible/active/selected/disabled 六态，出处 `docs/designs/web-ui/frontend-handoff.md` §3）遵循既有实现风格；禁用不可只靠灰（离线原因 + 提醒勾选）。非标 API 用 `as unknown as {...}` 双转型（禁裸 `any`，lint 红即改）。
4. **执行通则**（自足，不引用其他 plan）：①commit = `git add <显式路径>` + `git commit -m "<message>"`，禁 `git add -A`/`git add .`。②所有验证/断言命令在仓库根执行，子壳 `(cd ...)` 的 cd 不外泄。③创建文件父目录随建。④禁则与本文冲突 → 停步上报。⑤mock 生命周期：凡步骤需 mock，自带完整「Bash run_in_background 起 `go run .`（cwd=client-mock）→ 测 → `taskkill //F //IM client-mock.exe 2>/dev/null || true`」（产物名 client-mock.exe，U-UI-02 实测）。⑥证据件（.campaign/ 域）不入 git。
5. zustand ^5.0.15 与 @radix-ui/react-dialog 已在 `client/package.json` deps（U-UI-01 T1 钉版），无需安装。

## Review Focus（≤5）

1. **WS 验签对齐**：前端签名 vs mock 验签逐字一致（nonce 字节形态/编码）——不齐全断。锚 = T1-A2/A3。
2. **文件负路径**：>9 整批拒绝 + 目录拒绝两条可演示。锚 = T2-A2、T5 剧本 C。
3. **降级三选全通**：continue/cancel/strict 各自 e2e（API 侧）。锚 = T4-A2。
4. **进度真实性**：progress 数字全部来自 mock 帧，禁本地伪造/随机。锚 = T3-A1。
5. **demo 零泄漏**：非 demo 路径零自动动作；demo 选择器走 data-demo 属性。锚 = T5-A1/A3。

## 契约矩阵

| 契约项 | 值（逐字） | 消费 | 产出 |
|---|---|---|---|
| vite proxy | `server.proxy` 增两条：`"/api": {target:"http://127.0.0.1:8091", changeOrigin:true, ws:true}` 与 `"/__mock": {target:"http://127.0.0.1:8091", changeOrigin:true}`（`/api/v1/ws` 以 `/api` 前缀命中第一条，ws:true 覆盖升级） | T1 | T1 |
| REST 面（全带 `/api/v1` 前缀） | GET `/api/v1/health`；POST `/api/v1/devices/register` body `{public_key(b64), platform:"windows", name:"AeroFold-UI"}` → 响应 `{device_id, server_nonce, token}`；GET `/api/v1/devices/dev-receiver-01/presence`；POST `/api/v1/pair/prepare` `{key}` → `{receiver, online, need_confirm}`；POST `/api/v1/pair` body `{key, files:[{rel_path,size}], ipv6_enabled:true}` + 头 `Idempotency-Key: crypto.randomUUID()` → `{session_id, state?, expires_at?, confirm_timeout_seconds?}`；GET `/api/v1/sessions/{id}` → `{session_id, state, progress:{bytes_sent,total_bytes}, path_type?, updated_at}`；POST `/__mock/receiver/online` `{online}`；POST `/__mock/scenario` `{name, session_id?}`；POST `/__mock/consent` `{session_id, decision}`（字段以 mock 源码为准） | T1,T2,T4 | T1 |
| localStorage | `aerofold.device.v1` = `{device_id, token, privkey_b64, pubkey_b64, server_nonce}` | T1 | T1 |
| WS 握手 | 连 `ws://<location.host>/api/v1/ws`（dev 经 proxy）→ 5s 内发 `{"type":"device.auth","payload":{"device_id","sig":base64(sig-over-hexDecode(nonce))}}` → 成功收 `{"type":"device.authed","seq":1,...}`（逐字形态见 `client-mock/internal/api/ws.go`）；失败/超时对端 Close 4401；重连 2s 间隔上限 5 次，耗尽 → receiverOnline=false + console.error + REST 轮询兜底 | T1 | T1 |
| WS 事件→store 映射（全 16 接） | device.presence→receiverOnline；pair.accepted→state=connecting；pair.rejected→state=rejected(reason)；pair.timeout→state=expired；connect.progress→仅透传 lastEvent；connect.established→pathType=path_type；connect.failed→state=failed(reason)；path.changed→pathType=to；fallback.verifying→state=relay_verifying；fallback.verdict→verdict=accepted 则 state=transferring+pathType=relay，verdict=below_floor 则 state=awaiting_consent 且存 `{relay_region, measured_mbps}`（键名见 `client-mock/internal/api/scenario.go`）；degrade.narrative→narrative=steps+eta_seconds；transfer.progress→progress 更新（并写 prev 差分基点）；transfer.paused→state=paused(reason 原文)；resume.state→resumeHint 显示（state 不变）；transfer.completed→state=completed；transfer.failed→state=failed(reason) | T1,T3,T4 | T1 |
| store schema | sessionStore：`{sessionId, state, progress:{bytes_sent,total_bytes}, prev:{bytes_sent,ts}\|null, pathType, awaiting:{relay_region,measured_mbps}\|null, narrative, resumeHint, receiverOnline, lastReason}`；senderStore：`{files:[{rel_path,size,id}], keyInput, needConfirm}`；**checkbox 上线提醒 = 组件 useState**（挂起①） | T1 | T1 |
| 速率差分 | mbps = `(Δbytes × 8) / (Δt_ms / 1000) / 1_000_000`（十进制兆比特，契约 §2.4）；Δ 来源 = progress 帧 + 本地 `Date.now()`。示例锚：Δbytes=1,048,576（1 MiB）跨 Δt=1000ms → 8.389 mbps | T3 | T3 |
| 文件负路径 | >9 整批拒绝，文案逐字「单次最多 9 个文件」（C17）；目录项（`webkitGetAsEntry().isDirectory()`）拒绝，文案逐字「暂不支持文件夹，请按文件选择」（C18）；两者同现时**目录拒绝优先** | T2 | T2 |
| 状态→UI | pending=等待对方确认；connecting=正在尝试直连…；relay_verifying=正在测速…；awaiting_consent=弹知情框（AwaitingConsentDialog 受控 open）；transferring=进度条+mbps+链路 badge（lan→局域网 / udp_punch→P2P打洞 / tcp_punch→TCP打洞 / relay→中继兜底·占服务端带宽）；paused=「等待对端上线·进度保留」+reason 原文；completed/rejected/failed/expired=终态卡+reason | T3,T4 | T3 |
| 降级确认 | awaiting_consent 弹窗内容 = relay_region + measured_mbps + 预计耗时秒 = `total_bytes×8 / (measured_mbps×1_000_000)`（示例锚：100 MiB @ 3.2 mbps → 262.1s）+ 服务端带宽占用声明 + 三按钮「继续（接受中继速率）/取消/严格直连」→ `POST /__mock/consent {session_id, decision}`；Radix onOpenChange(false)（Esc/遮罩）= cancel；strict 后 mock 推 connect.failed{reason:"strict_mode_blocked"} → failed 态展示该文案 | T4 | T4 |
| demo 选择器 | 关键元素加 `data-demo` 属性：dropzone=`data-demo="dropzone"`、密钥输入=`"key"`、发送按钮=`"send"`、dialog 三按钮=`"consent-continue"|"consent-cancel"|"consent-strict"`、拒绝文案容器=`"reject-reason"`（T2/T4 实施时加，T5 demoRun 用 `document.querySelector('[data-demo=...]')` 定位） | T2,T4,T5 | T2,T4 |
| demo 剧本 | `?demo=1` 剧本 A happy：setReceiverOnline(true)→合成 drop 2 文件（File 构造 `new File([new Uint8Array(1024)],"demo-a.txt")` 等）→填 key=AF7K-2M9Q→点发送→runScenario happy→轮询 store 至 completed。`?demo=2` 剧本 B degraded：同前→runScenario degraded→等 state=awaiting_consent→点 consent-continue→等 completed。`?demo=3` 剧本 C 负路径：合成 drop 10 文件→断言 reject-reason 含「单次最多 9 个文件」→再 drop 目录项→断言含「暂不支持文件夹」；断言失败 = throw（进程非零退出，录证时可见）。每步间隔 ≥800ms；关键步 `document.title = "DEMO:<step>"` | T5 | T5 |

## 任务块

### T0：分支 `2026-09-25-u-ui-03-drag-progress-consent`（已切出）。核对 `git branch --show-current`，不符 = 停步上报。

### T1 传输接线层

画像: 性质=新增; 难度=集成; 领域词=[vite-proxy,webcrypto,ws-client,zustand]

步骤：①`client/vite.config.ts` 合并矩阵 proxy 两条。②`client/src/lib/api/rest.ts`：`ensureDevice()`（localStorage 命中即用；否则 WebCrypto `generateKey({name:"Ed25519"}, true, ["sign","verify"])` + `exportKey` → register → 存档）、`apiFetch`（自动 Bearer）、七封装（矩阵 REST 面逐字路径）。③`client/src/lib/api/ws.ts`：`connectWS(onEvent)` 按矩阵 WS 握手行实现；事件按矩阵「WS 事件→store 映射」全 16 条分发。④两 store 按矩阵 schema 建。⑤`client/e2e/flow.mjs`：node:crypto 生成 ed25519 → register → prepare/pair（AF7K-2M9Q，Idempotency-Key randomUUID）→ runScenario happy → 轮询 GET session（1s 间隔，超时 30s）至 state=completed → `console.log("FLOW-OK")`。mock 生命周期按通则⑤自带。

验证：
- T1-A1：`(cd client && npm run build && npm run lint)` → 双 0。
- T1-A2：`grep -n "base64" client/src/lib/api/ws.ts` 非空 **且** 实现注释含字面 `对齐 client-mock/internal/api/ws.go`（`grep -c "对齐 client-mock/internal/api/ws.go" client/src/lib/api/ws.ts` → ≥1）；编排者复核时对照两文件核字节形态。
- T1-A3：`node client/e2e/flow.mjs` 输出含 `FLOW-OK`（mock 生命周期已含）。
- commit：`git add client/vite.config.ts client/src/lib client/src/state client/e2e`；message `feat(ui): U-UI-03 T1 传输接线层（proxy/WebCrypto 设备身份/WS 全事件分发/双 store）`。

### T2 发送屏接线

画像: 性质=新增; 难度=集成; 领域词=[drag-drop,pairing,gating]

步骤：就地改 `client/src/screens/SendScreen.tsx`（它即 U-UI-01 T4b 保真版产物，结构不推倒）：①DropZone（`data-demo="dropzone"`）真拖拽：dragover 高亮；drop 遍历 `dataTransfer.items`，`webkitGetAsEntry` 经 `as unknown as {webkitGetAsEntry:() => {isDirectory:boolean; file:(cb:(f:File)=>void)=>void}}` 双转型；目录项 → 拒绝文案（矩阵逐字）；>9 → 整批拒绝（矩阵逐字）；同现目录优先；通过项（`entry.file(cb)` 取 File 或 fallback `item.getAsFile()`）入 senderStore（id=crypto.randomUUID()）。②点选 hidden input multiple 兜底。③清单真数据（移除/全清/汇总 size 求和）。④ReceiverStatusCard（既有组件，`client/src/components/ui/StatusDot.tsx` 复用）：ensureDevice 后 5s 间隔轮询 presence + WS device.presence 双通道更新。⑤密钥输入（`data-demo="key"`）绑 store；prepare 响应 need_confirm → needConfirm=true 显示「等待对方确认」。⑥发送按钮（`data-demo="send"`）gating：offline → disabled + 原因文案（id=send-offline-reason）+ 提醒 checkbox；online → 点击 = prepare → pair（keyInput 值；临时密钥即用户粘贴的 AF7K-2M9Q 形态密钥）→ sessionStore 写 sessionId/state=pending。同次点击内 prepare 后立即 pair（mock 语义允许；needConfirm 仅改显示，不阻塞 pair）。

验证：
- T2-A1：`(cd client && npm run build && npm run lint)` → 双 0。
- T2-A2：`grep -c "单次最多 9 个文件" client/src/screens/SendScreen.tsx` → ≥1；`grep -c "暂不支持文件夹" client/src/screens/SendScreen.tsx` → ≥1；`grep -c "data-demo" client/src/screens/SendScreen.tsx` → ≥3。
- commit：`git add client/src`；message `feat(ui): U-UI-03 T2 发送屏接线（拖拽负路径/在线门控/发起配对）`。

### T3 进度与状态渲染

画像: 性质=新增; 难度=集成; 领域词=[session-card,progress]

步骤：新建 `client/src/components/session/SessionCard.tsx` 按矩阵「状态→UI」逐态渲染；进度条宽度 = `bytes_sent/total_bytes×100%`；mbps 按矩阵差分公式（prev 基点在 ws.ts progress 分支更新）；链路 badge 映射逐字；paused 显示 reason 原文；终态卡含 reason。渲染位置 = SendScreen 主列文件清单卡下方（`data-demo="session-card"`）。

验证：
- T3-A1：`grep -c "pathType" client/src/components/session/SessionCard.tsx` → ≥2；`grep -rn "Math.random" client/src/components/session/ client/src/lib/` → 退出码 1（零命中）。
- T3-A2：build/lint 双 0。
- commit：`git add client/src`；message `feat(ui): U-UI-03 T3 SessionCard 全态渲染（差分速率+链路 badge）`。

### T4 降级确认链路

画像: 性质=新增; 难度=判断; 领域词=[radix-dialog,consent]

步骤：①`client/src/components/session/AwaitingConsentDialog.tsx`：Radix Dialog 受控 open=state==awaiting_consent；内容按矩阵降级行（含预计耗时公式与示例锚）；三按钮 + `data-demo="consent-continue|consent-cancel|consent-strict"`；onOpenChange(false) → consent(cancel)。②`client/src/components/session/DegradeNarrative.tsx`：渲染 narrative steps（stage/outcome/detail + eta_seconds），挂 SessionCard 内 awaiting/transferring 态下方。③wire 已在 T1 ws.ts（矩阵映射），本任务补 strict 文案态展示断言面。

验证：
- T4-A1：build/lint 双 0；`grep -rc "strict_mode_blocked" client/src --include=*.tsx` → 至少一文件 ≥1。
- T4-A2：`flow.mjs` 扩展三剧本（API 侧）：每遍 degraded → **轮询 GET session 至 state=awaiting_consent（1s 间隔超时 30s）** → POST /__mock/consent → 轮询终态断言：continue→completed；cancel→rejected；strict→failed 且响应含 strict_mode_blocked → `console.log("CONSENT-OK(continue/cancel/strict)")`。
- commit：`git add client/src client/e2e`；message `feat(ui): U-UI-03 T4 降级确认链路（Radix 三选+因果链+API 侧三剧本）`。

### T5 demo 模式 + 对账复跑

画像: 性质=新增; 难度=集成; 领域词=[demo-harness,evidence]

步骤：①`client/src/demo/demoRun.ts`：三剧本照矩阵 demo 行（定位全走 `[data-demo=...]`；断言失败 throw）。`client/src/main.tsx`：`const demo = new URLSearchParams(location.search).get("demo"); if (demo) import("./demo/demoRun").then(m => m.run(demo));`（**无 .ts 后缀**——tsconfig moduleResolution bundler 下 tsc 可解析，且过 T5-A1 的 grep）。②对账复跑（命令逐字自足，不引用他文）：仓库根执行 `(cd client-mock && MOCK_RECONCILE_OUT=../.campaign/evidence/ui/u03-contract-reconcile-rerun.md go test ./internal/reconcile -run TestContractReconcile)`，随后向该 md 顶部插入首行 `rerun@U-UI-03 2026-09-25`（读文件→前插→写回；证据件不入 git，gate 查存在性）。

验证：
- T5-A1：build/lint 双 0；`grep -c "demo" client/src/main.tsx` → ≥1；`grep -n 'import("./demo/demoRun")' client/src/main.tsx` → 非空。
- T5-A2：`test -s .campaign/evidence/ui/u03-contract-reconcile-rerun.md && echo RERUN-OK` → `RERUN-OK`；`grep -c "MISSING" .campaign/evidence/ui/u03-contract-reconcile-rerun.md` → stdout `0`；`head -1 .campaign/evidence/ui/u03-contract-reconcile-rerun.md` → 含 `rerun@U-UI-03`。
- T5-A3：`grep -c "DEMO:" client/src/demo/demoRun.ts` → ≥3。
- T5-A4：`node client/e2e/flow.mjs` 输出同时含 `FLOW-OK` 与 `CONSENT-OK(continue/cancel/strict)`。
- commit：`git add client/src client/e2e`；message `feat(ui): U-UI-03 T5 demo 三剧本+对账复跑`。

### T6 录证（编排者执行，零 commit）

起 mock + `npm run dev` → 录屏（ffmpeg gdigrab 桌面/窗口）依次驱动 `?demo=1`、`?demo=2`、`?demo=3`（三剧本连续录，含起止余量，总时长自然 ≥30s；不足则加录一遍 A）→ ffmpeg 转封装 `.campaign/evidence/ui/u03-demo-recording.mp4`（`-size +100k` 校验）→ tauri dev 冷启 `?demo=1` 截图一张归 `.campaign/evidence/ui/ref/` → 核对两 gate 文件（mp4 + rerun md）存在非空。fallback：gdigrab title 失败 → 全屏；再败 → 录屏降级为分步截图序列 + ruling 披露。

## 风险登记

| ID | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|
| R1 | WebCrypto Ed25519 形态与 mock 验签不匹配 | T1 全断 | 可逆 | T1-A3 node 侧先验 + 对齐 ws.go；node 过而浏览器不过 → 记 ruling 并用 node 侧 polyfill 位移排查 |
| R2 | proxy WS 升级失败 | T1 | 可逆 | 前端 WS 直连 `http://127.0.0.1:8091/api/v1/ws`（dev 明面端口），记 ruling |
| R3 | 端口占用（8091/5173） | T5/T6 | 可逆 | 换端口记 ruling |
| R4 | 录屏失败 | T6 | 可逆 | 逐级 fallback（title→全屏→分步截图），逐级注明 |
| R5 | 假绿（API 流测过、页面接线错） | 可信度 | — | T6 页面录证 = 实证；data-demo 步进标记 = 页面真实渲染证据 |

## 技能消费裁定

routing.yaml 缺席 → 工序 4 Phase 2 跳过（report 留痕）。无外部领域组件预绑定；引擎 = caliber:coder dispatch；审查席 = 编排者。彩排 v1 困惑点（对账命令不在场/.ts 后缀互斥/事件映射不全/server_nonce 来源/REST 前缀差/差分 schema/NEG 定义/data-demo 缺位等）已全部回写本 v2，无未决项。

## 停止点委托备案

可逆偏离记 ruling 继续；不可逆/危险才停（同前两单元）。
