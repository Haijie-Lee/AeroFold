# U-M2-08 真链路集成与演示闭环 — 实施 plan（v2 READY）

> **工序 3/3.5/4 收口总结**：三轮双声部对抗（轮 1 32 项：5 P1+11 P2+16 P3/Mechanical；轮 2 14 项：1 P1+3 P2+10 P3；轮 3 5 项：2 P2+3 P3）+ fresh 闸口 6 项（全部事实/落点级）+ litmus Phase 1 困惑点 24 项全落修；涟漪=是 8 项全落契约矩阵/跨任务引用同步。收敛判定：轮 3 后零未决 P1/P2（闸口/litmus 发现均为落点级补全，按 2026-09-24 放行判据直通）。技能消费裁定 12 行（预绑定，见 §7）；未决项 NO UNRESOLVED。审计全文=`.caliber/review-logs/2026-09-26-u-m2-08-real-link-integration-plan.md`。

> 2026-09-26。编排者：campaign program-forge F1 循环 U-M2-08 单元。读者 = 逐字执行者：除本文件与「Global Constraints」明示指针外不得依赖其他文档；每条命令/期望值均已实测或有实测出处标注。
> 分支：`2026-09-26-u-m2-08-real-link-integration`（已建，基线 = main d4f4420）。台账：`.caliber/exec/2026-09-26-u-m2-08-real-link-integration/progress.md`。

## 0. 对齐快照（L 级五段）

**目标重推**：把 UI 线交付（tag `aerofold-ui/u04-delivery` = c2f0513，外部门已核实在 origin）与 M2 线六单元服务端交付面做真链路集成，完成 M2 收口的最后单元：①UI 合入主干并在真服务端上跑通发送端控制面全流程（演示闭环）；②契约 delta 修订（contract v1.0→v1.1，DRIFT-LOG 2 条关闭）；③六项移交收口（relay-usage 发送侧 / WS 闸面重评 / attach 三判据+AC16 / KI-019 对称冻结 / 阶段3 择优评分 / quicprobe 走真实 rendezvous）。

**道层条款**：价值排序 = 判据诚实 > 演示完整 > 墙钟时间。不可妥协项：①判据零降级（SUSPENDED 断言必须真关闭或带新证据再挂起）；②server/crates 面改动测试全绿（数据面零回归铁律的本单元显式授权例外仍要求全量测试绿）；③`.campaign/` `.caliber/` 不入 git；④G4/G6 脱敏（sid %.8s、M2RELAY_TOKEN/M2RELAY_TICKET_KEY 真值与 32-hex 不入 git/文档/证据/命令回传）。失败形状 = 契约双写分叉 / UI 合入丢历史 / 拨号件假绿（不经 hub）/ 演示靠 mock 通道冒充真链路。

**开放决策点+方案选定记录**：编排者已裁定 D-1…D-15（progress.md「编排者裁定」节，2026-09-26）+ 轮 1 审查修订 D-16…D-18：**D-16（修订 D-1）UI 合入源 = `line/ui-slice` 分支 tip（0ebce4f；merge-base=main 侧 f355a9e——真跨 merge，main 侧 U-M2-07 批在其基线之后；含 post-tag 修订：checklist v2 八项假设版/components/ui/Onboarding.tsx/rest.ts+ws.ts 增量）——交付 tag `aerofold-ui/u04-delivery`（c2f0513）为该分支 lineage 内祖先快照，作外部门出处证据在 merge 信息中引用，不再作 merge 源**；D-17 新拨号件命名 = `tools/relaypair`（`pairprobe` 名被 U-M1-07 iroh 探针占用，不动不退役）；D-18 心跳形态 = 应用层 `{"type":"heartbeat"}` 文本帧（浏览器无法发协议层 ping、服务端判死只看入站数据帧）。其余关键项：契约=REVISION 升 v1.1（先合 UI 后修契约）；attach 拨号件=Rust 新 crate 复用 `aerofold-transport-relay` 框架（不在 Go 重写线格式）；KI-019=guest 侧对称冻结；择优评分=transport-quic controller 层；演示拓扑=**ssh 反向隧道**（`ssh -N -L 8091:127.0.0.1:8080 ecs-prod`，vite proxy 目标 `127.0.0.1:8091` 逐字不变；**一切 /api/* 控制面走隧道基址——公网 Caddy 无 /api/* 路由实测 404**；公网 Caddy 路由与 SG 3478/3479/udp 放行同批呈用户，本单元不动 Caddyfile）；演示验收=双轨（脚本判据+录屏人证）。

**挂起项（带触发器）**：①SG 3478/3479/udp 放行（用户侧；本单元收口呈报批随附）；②公网 /api/* Caddy 路由（部署收口项，触发=用户批准部署变更时）；③引擎数据面全量集成（tus/断点续传/传输进 Tauri——后续程序，触发=M3 立项）；④接收端系静态屏接线（57 按钮中接收/云端屏约 54 个——触发=M3 接收端程序）；⑤Idempotency-Key 服务端执法（触发=M3+ 服务端加固批；本单元仅在契约注记实施状态）。

**前提清单**（全部已实证，出处 stage1-alignment.md §2/§3，2026-09-26）：tag 可达且两 repo 同 commit；client/ client-mock/ 仅在 UI 线；契约两副本分叉（tag=v1.0 出仓快照，main 含 relay-usage/QUOTA_EXCEEDED 新语义）；DRIFT-LOG 主线 1 条 / tag 2 条；GOCACHE 目录在；cargo 直调路径 `C:/Users/Administrator/.rustup/toolchains/stable-x86_64-pc-windows-msvc/bin/cargo.exe` 在；node v24.13.0 / npm 11.10.0 在；本地 docker 不可用（部署验证全走 `ssh ecs-prod`）；ECS 6 容器健康、m2relay version=e4、E4_PATHS=false、**公网 /api/* 404 实测**、`/conns` HTTP 端点不存在（观测面=/metrics 与 conns.log 文件）；部署态 goose v5（relay_usage 表已迁移）。

## 1. Global Constraints

- G1 语言与依赖：Go 1.27（server/ 与 client-mock/ 各自 module）；Rust workspace（根 `Cargo.toml [workspace.dependencies]` 唯一钉版口）；零新增 Go 依赖（G2 惯例，本单元 Go 面仅 server/internal/httpapi 小改 + server/cmd/wsprobe 小改 + client-mock registry/reconcile 行更新，零新依赖）；Rust 面：允许引用 workspace 既有依赖族（tokio / tokio-tungstenite / rustls / serde / serde_json，按既有钉版）与 tools 族既有 clap 4（tools/quicprobe 已钉用，新工具照抄其版本行）——**禁引入其他新外部依赖族**（reqwest/ureq/anyhow 等一概不进；HTTP/1.1 客户端手写 tokio TcpStream，http:// only，见 T4）。
- G2 数据面零回归（本单元显式授权例外）：允许触碰 `server/internal/relay/`、`server/internal/httpapi/`、`server/cmd/wsprobe/`、`crates/`、`tools/quicprobe`、`tools/m2probe`、`tools/relaypair`（新件）——前提：`go test -race ./...`（cwd=server/，`export GOCACHE=F:/workspaces/AeroFold/.gotmp/.gocache`）全绿 + `cargo test`（workspace）全绿 + wire/vectors 两侧同吃不变。`server/internal/relay/hub.go` 与 `server/internal/relayticket/` 语义禁改（本单元无授权改其中继语义；T7 只改 httpapi 推送面）。
- G3 G4/G6 脱敏：任何证据/文档/commit/命令回传中 sid 用 `%.8s`；token/ticket 真值、32-hex 串零出现。
- G4 Git 纪律：显式路径 `git add <path>` 禁 `-A/-u`；coder 不 push（编排者收口统一 push）；每任务验证通过后立即 commit 再进下一任务（commit 时点=验证后立刻，逐任务一 commit；规则 F 写死）。
- G5 长脚本纪律：任何 >4KB 的脚本/命令序列一律 Write 落盘后执行（Bash 工具静默截断陷阱）；`/tmp` = `C:\Users\Administrator\AppData\Local\Temp`；判据命令在 ECS 侧 ssh 内执行时用 `MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*'` 防路径改写。
- G6 判据纪律（learnings 三教训）：判分器判据带领域态断言（bytes>0/phase=complete/事件链），禁裸 exit 0；公网数据面判据不得只在 ECS 内自环跑（真公网轮=本机发起）；本地 curl（Schannel）不做 TLS 判据权威，公网 TLS 判据由工具链（wsprobe/quicprobe/relaypair）或 ECS 侧 curl 产出。
- G7 执行引擎：coding-forge（代码主导）。实现者=`caliber:coder` dispatch；审查者独立席（≠执行者上下文）。
- G8 验证基线命令（每任务验证节的公共前缀，后文以「基线绿」指代）：
  - Go server：`cd server && export GOCACHE=F:/workspaces/AeroFold/.gotmp/.gocache && go test -race ./...`（期望全包 ok，零 FAIL）
  - Rust workspace：`C:/Users/Administrator/.rustup/toolchains/stable-x86_64-pc-windows-msvc/bin/cargo.exe test --workspace`（cwd=仓库根；期望全绿；火绒 shim 禁用——一律直调该绝对路径）
  - client-mock：`cd client-mock && go test -race ./...`（独立 module）
  - client：`cd client && npm run lint && npm run build`（node v24.13.0 实测在）

## 2. Review Focus（审查者必读——spec 隐含、最可能伤真实用户的失效模式）

1. **心跳缺失 → 真链路 WS 45s 判死**：契约 §4.1 心跳行（docs/api/contract-v1.md:181）「15 s 双向心跳；服务端连续 45 s 未收到判定离线」。UI 不发心跳 = 演示中 presence 掉线、演示假死。→ 验证钉=T9-8（真链路 WS 长连 >50s 存活；T8a 验证节只钉常量在场）。
2. **attach 次序违规**：hub host-first（`server/internal/relay/hub.go` attachLocked；guest 先到站被停靠等待，配对窗口超时 4003）。relaypair 必须先拨 host 腿再拨 guest 腿。→ 验证钉=C-D 成功判据（字节恰等+双 attach true）+T9-1 三轮采样。
3. **FPX 前缀口径错位**：中继路径应用数据前有固定前缀（`crates/aerofold-transport-quic/src/controller.rs` `consumed_relay_prefix()` 恒 39）。relaypair 的字节口径必须与 `aerofold-transport-relay` 现行实现逐字一致（直接复用其代码，禁止自拼 39 常量）。→ 验证钉=同上（复用即口径一致；T9-1 字节恰等闭环）。
4. **推送载荷变更破坏既有消费者**：T7 给 WS 推送 `connect.session_offer` 填 rate_hint 后，wsprobe rendezvous 的 stderr 帧 dump 与五行输出解析必须回归不红。→ 验证钉=T9-2/T9-4（新件 wsprobe rendezvous 轮跑通=解析回归实证；G8 Go server 全绿覆盖 server 侧）。
5. **契约 v1.1 编辑打破对账门**：client-mock reconcile 测试硬断言 REST=30/WS=31 行（`client-mock/internal/reconcile/reconcile_test.go`）。v1.1 只许改叙述行/请求体节/头注，禁动 §3.6 与 §4.2 的表体行集合。→ T2 验证钉：reconcile 测试全绿 + 统计行逐字不变。

## 3. 契约矩阵（跨任务契约，各任务 Interfaces 块逐字一致）

| ID | 契约 | 定义（唯一权威=本表） | 生产者→消费者 |
|---|---|---|---|
| C-A | relay-usage 上报 | POST `/api/v1/sessions/{id}/relay-usage`，JSON 体 `{"reporter":"host"\|"guest","bytes":<int64>>0}`；响应 `200 {"recorded":<bool>,"left":<int64>}`（重放 recorded=false）。GET 同路径 → `{"quota_bytes","used","left","unlimited"}`（契约 v1.0 §3.6 :143-144 已载，本单元不改其语义） | T4 实现 → T9 验收消费 |
| C-B | UsageReporter trait（Rust） | **trait 归属裁定（litmus 补钉）：`UsageReporter`/`ReportAck`/`ReportError` 全部定义在 `crates/aerofold-transport-relay`（与 Params 同 crate，零反向依赖）；`crates/aerofold-report` path 依赖 transport-relay 并为 `ReportClient` 实现该 trait**。签名：`pub trait UsageReporter: Send + Sync { fn report(&self, session_id: &str, reporter: &str, bytes: u64) -> Result<ReportAck, ReportError>; }`（**同步签名**——`Arc<dyn UsageReporter>` 需 dyn 兼容；`ReportClient` 的实现体内部桥接 async：`tokio::task::block_in_place(|| tokio::runtime::Handle::current().block_on(self.post_relay_usage(...)))`，无 runtime 上下文时返回 `ReportError::Io`）。`pub struct ReportAck { pub recorded: bool, pub left: i64 }`；`ReportError` 枚举含 Io/Http/Protocol 变体。transport-relay `Params`（实测 connect.rs:37 `#[derive(Debug, Clone, Copy)]`）新增字段 `pub usage_reporter: Option<Arc<dyn UsageReporter>>` 加在末尾——**该字段非 Copy 非 Debug：从 derive 移除 `Copy, Debug`（保留 Clone）；按值复制点与 `{:?}` 格式化点均由编译器报错逐一指路处置；字面量构造点补 `usage_reporter: None`**；`cargo test --workspace` 编译通过=全部处置完成的证据。`reporter` 实参取连接实际角色（ticket.role 映射 `"host"/"guest"`，禁硬编码——契约 :143 角色一致性执法） | T4 定义 → T3（relaypair 装配 HTTP 实现）、T6（quicprobe 冻结窗口模式可选装配） |
| C-C | aerofold-report crate | 新 crate `crates/aerofold-report`（**根 Cargo.toml `members=crates/*` glob 自动纳入 workspace，无需改 members——实测 2026-09-26 根 Cargo.toml；G8 的 `cargo test --workspace` 因此天然覆盖本 crate**）：`pub struct ReportClient { base_url: String, token: String }`；`pub async fn post_relay_usage(&self, session_id: &str, reporter: &str, bytes: u64) -> Result<ReportAck, ReportError>`——端点 `POST {base_url}/api/v1/sessions/{id}/relay-usage`、体 `{"reporter":...,"bytes":...}`（C-A）；`pub async fn get_candidates(&self, session_id: &str) -> Result<Vec<Candidate>, ReportError>`——端点 `GET {base_url}/api/v1/sessions/{id}/candidates`（契约 §3.6 在载），响应包络推定 `{"candidates":[{type,ip,port,priority}]}`（与 POST 体对称；执行时以 handler 实文核正，不符记 Ruling）；`Candidate { r#type: String, ip: String, port: u16, priority: i64 }`。HTTP/1.1 手写实现边界：仅 `http://` 明文（经 ssh 隧道/ECS 内网用——**公网控制面不可达，/api/* 全部走隧道基址，实测 2026-09-26 公网 404**）；仅支持 `Content-Length` 响应，遇 `Transfer-Encoding: chunked` 返回 `ReportError::Protocol("chunked unsupported")`；JSON 序列化用 serde_json（workspace 钉版） | T4 定义 → T3/T6/T9 消费 |
| C-D | relaypair CLI | 新 crate `tools/relaypair`（**命名裁定：`pairprobe` 名已被 U-M1-07 iroh 双端标定探针占用（commit 3056315，iroh/clap/anyhow，不动不退役），新件避开撞名**）：`relaypair --url <ws(s)://host/m2relay/pair> --session <SID> --host-ticket <T> --guest-ticket <T> --bytes <N> [--report-url <http://…/api/v1>] [--token <JWT>]`。行为：先 host 腿 WS 拨号+attach，成功后 guest 腿；双腿间经中继做小流（host→guest 发 N 字节，复用 `aerofold-transport-relay` 框架）；guest 收满 N 字节后双腿正常收尾。**成功判据=字节恰等（guest 实收==N）+双腿 attach 均 true**；close code 为信息字段——合法集={1000 standard, 4000…4008 注册表名}（`wire/vectors/closecodes.json` 实测 2026-09-26：注册表仅 4000-4008 九个错误语义码，无 complete 类成功码；干净收尾的 4002 PEER_GONE 属对端先退的良性拆除形态）。stdout 末行 JSON：`{"scenario":"relay-pair","host_attach":<bool>,"guest_attach":<bool>,"bytes":<N 实收>,"close_code":"<名或 1000>","session":"<SID %.8s>"}`。`--report-url`+`--token` 在场时 host 腿收尾调 C-A 上报（bytes=实发数，reporter=实际角色） | T3 实现 → T9 验收消费（tools/m7/m7-judge.sh 兼容逐行 JSON） |
| C-E | 择优评分函数 | `crates/aerofold-transport-quic/src/score.rs`：`pub fn path_score(throughput_mbps: f64, rtt_ms: f64, is_relay: bool) -> f64`，公式 `score = throughput_mbps * (1.0 - if is_relay { 0.35 } else { 0.0 }) * (200.0 / (200.0 + rtt_ms))`（relay_penalty=0.35 锚 SRS :576；rtt 因子半衰 200ms——200ms RTT 时因子 0.5，单调递减有界；**常量单点定义——0.35 只允许出现在常量声明一行，测试内禁再写字面量**）。PathController 消费两态（litmus 张力消解裁定）：**优先=决策点直接以 score 比较取优；实文结构不支持直接比较时=score 写入决策日志/事件留痕并台账记 Ruling——两态均算达成 C-E 消费**。quicprobe 末行 JSON 增 `"score":<f64>` 字段（T6 落） | T5 实现 → T6（quicprobe 输出）、T9（fixture 断言） |
| C-F | quicprobe 新模式/扩展 | ①`relay-candidates` 模式：`quicprobe relay-candidates --api <http://…> --session <SID> --token <JWT> [--role host]`——调 C-C `get_candidates` 拉对端候选并按既有 pair 逻辑发起 QUIC 竞速，末行 JSON 增 `"source":"rendezvous"`；②既有 `pair` 模式增旗标 `--freeze-window-guest-write`（KI-019 验证：host 触发冻结晋升窗口期间 guest 持续写），末行 JSON 增 `"guest_freeze_overflow_bytes":<u64>` 与 `"score"`（C-E） | T6 实现 → T9 验收消费 |
| C-G | wsprobe 五行→六行 | rendezvous 输出在原五行（SESSION_ID/SID/HOST_TICKET/GUEST_TICKET/TOKEN_A）后追加第六行 `RATE_HINT=<i64>`（值=relay-offer GET 同源 hint.go 计算结果；默认部署=0）。仅追加行，不改五行次序/格式（既有 judge 解析兼容） | T7 实现 → T9 闸面重评判据消费 |
| C-H | contract v1.1 变更集 | ①头部版本行：`# AeroFold API 契约 v1.0（定版）`→`# AeroFold API 契约 v1.1（定版）`+`> 版本：v1.1（2026-09-26，U-M2-08 REVISION/MINOR：解除在途扩展标注/§4.2 事件数叙述修正/§3.9 peer_device_id 补载/Idempotency-Key 实施状态注记）`；②删除 :10 整行（其全文=「> **快照基线条件标注**：出仓时 U-M2-03（会合面）尚未收账 → §3.6 候选交换段与 §4 WS 信令段带【在途扩展】标注；U-M2-03 收账后由 M2 线更新本文件（以 M2 线后续更新为准），届时移除在途标注。」——出仓派生声明块其余行保留）；③:130 整行替换为「> 候选交换端点/语义已随 U-M2-03（会合面）定版（WS 入站半程、relay-offer 等）；信令载荷权威=docs/architecture/wire-contract-relay.md C.12。」；④:186 整行替换为「> WS 信令段已随 U-M2-03（会合面）定版：`connect.candidates` 入站半程、`connect.session_offer` 事件（载荷见 docs/architecture/wire-contract-relay.md C.12）。」+ :184 标题 `全量 30 事件`→`全量 31 事件`（表体 31 行为权威，锚 DRIFT 第 2 条）；⑤§3.9 diag checks 请求体描述处补一行文样：「请求体含 `peer_device_id`（string，对端设备 ID，必填——缺失 400 VALIDATION_FAILED，实测锚=TODO 2026-09-25 行）」；⑥Idempotency-Key :85 行尾追加「**实施状态：服务端执法端点暂无（tracked：docs/TODO.md 2026-09-22 行）**」；⑦文件尾部修订日志按 ：254 既有形态追加：「> 2026-09-26 U-M2-08（REVISION/MINOR）：解除 §3.6/§4.2【在途扩展】标注（U-M2-03 定版）；§4.2 标题事件数 30→31（以表体为准）；§3.9 diag checks 请求体补 `peer_device_id` 必填；§4.1 Idempotency-Key 行补实施状态注记。」。**禁改 §3.6/§4.2 表体行集合**（Review Focus 5）；行号均为 2026-09-26 main 侧基线，执行以本行内引号文本锚为准 | T2 实现 → T2/T8 消费（mock registry、DRIFT 关闭） |
| C-I | UI 心跳常量 | `client/src/lib/api/ws.ts`：`const HEARTBEAT_INTERVAL_MS = 15000`（值锚契约 :181「15 s 双向心跳」）。心跳形态（已定案，无需执行时二选一）：**应用层 JSON 文本帧 `{"type":"heartbeat"}` 每 15s 一发**——契约 §4.1 未规定客户端心跳消息类型（实测 2026-09-26），且浏览器 WebSocket API 无法主动发协议层 ping 帧；服务端 45s 判死只看入站数据帧（server ws.go 读循环，未知 type 容忍不关连——`server/internal/httpapi/ws_inbound_test.go` gossip/broken-JSON 先例），应用层文本帧即可续命。node 侧（flow.mjs 真模式）同形态独立实现 | T8a 实现 → T9 演示存活判据 |
| C-J | rest.ts 新封装 | `client/src/lib/api/rest.ts` 新增五个导出（litmus 补钉 body 形状）：`getRelayOffer(sessionId)`→GET `/sessions/{id}/relay-offer`（响应字段集以 OfferPayload json tag 实文为准）；`getRelayUsage(sessionId)`→GET `/sessions/{id}/relay-usage`（C-A 响应形态）；`acceptSession(sessionId)`→POST `/api/v1/sessions/{id}/accept`（body=无/空——契约未载 body，执行时以 handler 实文为准，不符记 Ruling）；`rejectSession(sessionId, reason)`→POST `/api/v1/sessions/{id}/reject` body `{"reason": reason}`（契约 §3.6 已载）；服务端推送 `connect.session_offer` 载荷键名以 OfferPayload 的 json tag 实文逐字为准（`rate_hint` 键与 GET relay-offer 响应一致）。放既有 rest.ts 导出区，复用其 fetch 封装与错误路径 | T8a 实现（accept/reject 为 T8b 落）→ T8b/T9 消费 |

## 4. 任务块

> 执行顺序（D-17 轮 1 修订后依赖序）：**T1→T2→T4→T3→T5→T6→T7→T8a→T8b（T8c 可与 T8a/T8b 并行）→T9→T10**。依赖边：T2 依赖 T1（D-8）；T3 消费 T4 的 C-B/C-C（**T4 先于 T3**）；T6 消费 T5 的 C-E；T8 依赖 T1+T2；T9 依赖 T3–T8；T10 收尾。每任务一 commit（G4）。

### T1 UI 线合入主干

画像: 性质=操作; 难度=集成; 领域词=[git merge, UI 线, worktree, 合入]
技能消费: [resolving-merge-conflicts, flash-model-code-discipline, verification-before-completion]

Interfaces: Consumes=`line/ui-slice`（tip 0ebce4f，D-16）；Produces=主干上的 client/ client-mock/ docs/api/DRIFT-LOG 第 2 条 + client-mock reconcile 对 main 契约的行数对齐。

步骤：
0. 开工前置：`git branch --show-current` 确认在 `2026-09-26-u-m2-08-real-link-integration`；`git status --porcelain` 确认工作区净（用户未跟踪文件 docs/plans/2026-09-24-*.md 与 tools/count_loc.py 允许在列，禁卷入提交）；`mkdir -p .caliber/tmp`。
1. `git merge line/ui-slice --no-ff -m "merge: U-M2-08 T1 UI 线交付合入主干（外部门 tag aerofold-ui/u04-delivery=c2f0513；源=line/ui-slice 0ebce4f，含 post-tag checklist v2/Onboarding/favicon 修订）"`。本地 `line/ui-slice` 分支实存（UI worktree 检出中，无需 fetch）。**本 merge 为真跨 merge（merge-base=f355a9e），`git merge-tree` 干跑实测（2026-09-26，轮 2 审查 F1）冲突面=`.gitignore` 与 `docs/learnings/INDEX.md` 两侧各自追加行**——解决=两侧行全保留（并集，**保序：main 侧行在前、UI 侧追加行在后**）；`docs/api/DRIFT-LOG.md` 预期自动并集（main 1 条+UI 2 条），若冲突也按并集解决；`docs/api/contract-v1.md` 若冲突=**取 main 侧**（`git checkout --ours docs/api/contract-v1.md` 后 `git add`；UI 侧对该文件零改动，预期不冲突）。冲突解决后 `git add <已解决文件>` 并完成 merge commit。
2. `git merge` 完成后核基线：`git ls-tree HEAD client client-mock --name-only` 两行都在；`grep -c "| open" docs/api/DRIFT-LOG.md` 期望 **2**（实测 2026-09-26 基线：main 1+UI 增 1；注意禁用裸词 `open` 计数——头注纪律行含该词会 +1）。
3. **client-mock reconcile 对齐 main 契约（轮 1 审查 F3 实证：reconcile 门实测吃 `../docs/api/contract-v1.md` 真文件，main 侧 REST 表=32 行——U-M2-06 relay-usage POST/GET 两行，tag 侧=30，不处置则本任务步 5 的 client-mock 基线必红）**。编辑清单五件（轮 2 审查 F3 补全 + 轮 3 N3-1，实文定位）：
   a. `client-mock/internal/reconcile/contract_parse.go`：const `wantRESTLines` 30→**32**；
   b. `client-mock/internal/reconcile/reconcile_test.go`：EXCL 条件值 `16`→**18**（含 Fatalf 文案与「恰 IMPL 14 + EXCLUDED 16」注释行同步）；
   c. `client-mock/internal/reconcile/registry.go`：照既有 EXCLUDED 行形态补两行（relay-usage POST/GET，排除理由=「mock 无账务面实现，U-M2-06 新增端点」）；
   d. `client-mock/internal/reconcile/reconcile_test.go` 内 renderReport 两处静态统计串 `EXCLUDED 16`→**18**；
   e. 注释面随手同步（非断言面）：registry.go/contract_parse.go/reconcile_test.go 头注中的 30/16 计数字样（如「REST 全量 30 行」「恰 IMPL 14 + EXCLUDED 16」「── EXCLUDED 16 ──」）同步为新值，防弱执行者见旧注释误回退。
4. 主 worktree 首次装 client 依赖：`cd client && npm install`（lockfile 随分支合入；期望 exit 0 且无 ERR! 级输出）。
5. 基线绿四件套跑齐（G8）：Go server / Rust workspace / client-mock / client lint+build。Rust workspace 此时应与 merge 前等价（client/src-tauri 不在 workspace members，预期不参与编译——若 cargo 报 src-tauri 相关错，记台账并核查根 Cargo.toml members 行）。

验证期望：
- `git log --oneline -1` 含 `merge:` 前缀且为 merge commit（`git cat-file -p HEAD | grep -c "^parent"` 期望 **2**）。
- `git ls-tree HEAD --name-only | grep -cE "^(client|client-mock)$"` 期望 **2**。
- `grep -c "| open" docs/api/DRIFT-LOG.md` 期望 **2**。
- `grep -c "relay-usage" docs/api/contract-v1.md` 期望 **≥4**（main 侧基线实测 2026-09-26 = 4 处：:143/:144/:247/:254；合入后不得变少）。
- `cd client-mock && MOCK_RECONCILE_OUT=.caliber/tmp/u08-reconcile-t1.md go test ./internal/reconcile -run TestContractReconcile` 绿，统计行数值=`REST 32、IMPL 14/EXCL 18、WS 31、IMPL 21/EXCL 10、MISSING=0`。
- G8 四件套全绿。

### T2 契约 v1.1 REVISION + DRIFT 关闭 + mock 对账同步

画像: 性质=文档; 难度=集成; 领域词=[契约修订, REVISION, DRIFT-LOG, reconcile, SemVer]
技能消费: [contract-first, flash-model-code-discipline, verification-before-completion]

Interfaces: Consumes=C-H 变更集、main 版 contract-v1.md（T1 后仍为 main 侧）；Produces=contract-v1.1、DRIFT-LOG 两行 closed、client-mock reconcile 回归绿。

步骤：
1. 依 C-H 逐字实施 7 处编辑（Edit 工具精确串匹配）：**:10 处=删除条件标注句（C-H ②）；:130/:186 两处=替换为定版指针文本（C-H ③④）**；其余 4 处按 C-H ①⑤⑥⑦；禁止动 §3.6/§4.2 表体行。
2. `docs/api/DRIFT-LOG.md`：两行处置状态格**整格替换**为 `resolved（2026-09-26 随契约 v1.1 修订落地，锚=§3.6/§4.2 头注定版指针 + §4.2 标题 31 事件修正）`——旧括注（如「open（U-M2-03 收账后…）」）一并移除，禁留双括注。处置状态枚举语义见该文件头注。
3. client-mock 同步核查：`cd client-mock && MOCK_RECONCILE_OUT=.caliber/tmp/u08-reconcile-v11.md go test ./internal/reconcile -run TestContractReconcile -v`——v1.1 未动表体行，统计行数值期望 `REST 32、IMPL 14/EXCL 18、WS 31、IMPL 21/EXCL 10、MISSING=0`（与 T1 步 3 对齐后基线一致；分隔形态以实际输出为准，不作逐字断言）。若 registry 解析的是标题行数字而非表体行数，标题 30→31 改动会破断言——此时同步修 `client-mock/internal/reconcile/registry.go` 的解析期望为 31 并在台账记 Ruling；两态都以 reconcile 测试绿为完成判据。
4. 若 v1.1 使 mock 面 MISSING>0：停，上报编排者（本变更集无新端点，T1 步 3 已对齐行数，预期不发生）。

验证期望：
- `grep -c "在途扩展" docs/api/contract-v1.md` 期望 **0**（基线实测 2026-09-26 = 3，全部在 C-H ②③④ 处置范围）。
- `grep -c "全量 31 事件" docs/api/contract-v1.md` 期望 **1**；`grep -c "全量 30 事件" docs/api/contract-v1.md` 期望 **0**（基线=1）。
- `grep -c "peer_device_id" docs/api/contract-v1.md` 期望 **≥1**（基线=0，实测 2026-09-26）。
- `grep -c "v1.1" docs/api/contract-v1.md` 期望 **≥2**（头部版本行+修订日志行）。
- `grep -c "| resolved" docs/api/DRIFT-LOG.md` 期望 **2**；`grep -c "| open" docs/api/DRIFT-LOG.md` 期望 **0**。
- reconcile 测试绿且统计行满足步骤 3 期望。
- 基线绿四件套（client-mock 面必须重跑）。

### T3 relaypair 拨号件（Rust 新 crate）

画像: 性质=新增; 难度=集成; 领域词=[Rust, WS pair, 中继框架, 拨号, attach]
技能消费: [test-driven-development, rust-patterns, rust-testing, flash-model-code-discipline, systematic-debugging(故障时)]

Interfaces: Consumes=C-B/C-C/C-D、`crates/aerofold-transport-relay`（conn/connect/pipe 既有框架）、`crates/aerofold-wire`（close code 注册表）；Produces=`tools/relaypair` crate（独立 crate，path 依赖 crates/*，形态比照 tools/quicprobe 的独立 crate+独立 target 惯例——**不加入根 workspace members**；cargo 直调绝对路径构建）。**前置：T4 已完成**（消费其 C-B/C-C）。

步骤：
1. 建 crate `tools/relaypair`（Cargo.toml：独立 crate，形态比照 tools/quicprobe；依赖 `aerofold-transport-relay = { path = "../../crates/aerofold-transport-relay" }`、`aerofold-wire`、`aerofold-report = { path = "../../crates/aerofold-report" }`（T4 产物）及 workspace 既有族（tokio/tokio-tungstenite——版本行照抄根 Cargo.toml `[workspace.dependencies]` 实文）；CLI 参数解析比照 tools/quicprobe 的 clap 4 形态（G1 允许））。**命名禁用 `pairprobe`**（U-M1-07 既有资产，D-17）。
2. 实现 C-D 行为：`--url` 为 m2relay `/m2relay/pair` WS 端点（公网数据面轮走 `wss://203-0-113-10.sslip.io/m2relay/pair`）。attach 次序：**先 host 后 guest**（Review Focus 2）。双腿 WS 库=照抄 aerofold-transport-relay 现行依赖（tokio-tungstenite，workspace 钉 0.30.0）。**TLS 坑内联（learnings 2026-09-24 形状，T3 必读）**：rustls 0.23 必须 process 级 CryptoProvider——根 Cargo.toml `[workspace.dependencies]` 已显式 `rustls = { features = ["ring"] }`（使用方声明形态照抄 transport-relay 的 Cargo.toml 实文）；零 provider 时 `ClientConfig::builder()` 直接 panic（双平台确定性）。数据面：复用 transport-relay 既有读写路径发 N 字节（禁止自拼 FPX 前缀——Review Focus 3）。收尾：guest 收满 N 字节后双腿正常收尾——**收尾动作=复用 transport-relay 既有 graceful close 路径（若框架已提供）或双腿各发 WS Close(1000) 后等对端回执再断**；close code 落 C-D 合法集（1000 或注册表码，4002 为良性拆除形态；**注册表无成功语义码，禁找「complete」**）。
3. 单元测试（表驱动，用例具名）：①必填参数缺失（如无 --session）→ clap 参数错误**退出码 2**、stderr 含缺失旗标名；②`--url` 指向 `ws://127.0.0.1:1/`（未监听端口）→ 拨号失败、**退出码 1**、stderr 含该 URL；③`--report-url` 缺席时不上报（UsageReporter=None 路径，末行 JSON 仍完整输出、退出码 0）。
4. 本地构建：`cd tools/relaypair && <cargo 绝对路径> build --release`（期望 exit 0，产 `target/release/relaypair.exe`）。真链验收属 T9，本任务不含。

验证期望：
- `cargo test`（relaypair 目录内）3 用例全绿。
- clippy 或零 warning 二选一：若 quicprobe/transport 族有 clippy 配置形态则照抄 `clippy -- -D warnings`；无则 `cargo build --release` 零 warning，选择记台账。
- `grep -rn "pairprobe" tools/relaypair/` 期望 **0 命中**（D-17 撞名防回归）。

### T4 relay-usage 发送侧（Rust：钩子 + HTTP 客户端 crate）

画像: 性质=新增; 难度=集成; 领域词=[Rust, relay-usage, HTTP 客户端, ConnStats, 上报]
技能消费: [test-driven-development, rust-patterns, rust-testing, flash-model-code-discipline]

Interfaces: Consumes=C-A/C-B/C-C、`crates/aerofold-transport-relay/src/conn.rs`（RelayConn 收尾点：Drop/poll_shutdown 附近既有收尾路径）、`crates/aerofold-transport/src/lib.rs` ConnStats；Produces=C-B trait + Params 字段、C-C crate、transport-relay 收尾上报调用。

步骤：
1. 建 `crates/aerofold-report`（C-C 签名逐字）。HTTP/1.1 手写要点（全部写进代码注释头部）：tokio TcpStream + `POST path HTTP/1.1\r\nHost:…\r\nContent-Type: application/json\r\nAuthorization: Bearer <token>\r\nContent-Length: N\r\nConnection: close\r\n\r\n<body>`；响应解析仅 `HTTP/1.1 2xx` + `Content-Length` 定长体；chunked/重定向/1xx 一律 `ReportError::Protocol` 显式失败。serde_json 序列化体（C-A 请求体形状逐字）。
2. transport-relay `Params` 末尾加 `pub usage_reporter: Option<Arc<dyn UsageReporter>>`（移除 Copy/Debug derive 见 C-B）。收尾点：RelayConn 结束（Drop 前的显式收尾路径，与既有 stats 归集同点——以 conn.rs 实文为准，取「会话字节确定后」的时点）调用 `usage_reporter.report(session_id, <实际角色>, bytes_sent)`——**reporter 实参=连接 ticket.role 映射的 `"host"/"guest"`，禁硬编码**（契约 :143 角色一致性执法；本单元仅 relaypair host 腿装配，guest 侧装配留注释+台账钉明）。**调用失败只记日志/tracing 不影响连接收尾**（上报是通知语义，契约 :145 fail-closed 是服务端面语义，客户端重试不属于本单元——记入 plan 挂起：客户端重试策略，触发=生产客户端接入批）。
3. 单元测试：①C-C 对本地 mini HTTP server 断言请求行/头/体逐字与 C-A 一致、`recorded:true` 解析——server 用 `std::net::TcpListener`+`std::thread`（同步实现，与被测 async 无关）；②chunked 响应→`ReportError::Protocol`；③`UsageReporter for ReportClient` 的同步桥接（`block_in_place+block_on`）在有 tokio RT 的 `#[tokio::test]` 内跑通；④Params 既有构造/复制点全部处置（编译器指路补 None/改按引用）后 `cargo test --workspace` 编译通过=证据。

验证期望：
- workspace `cargo test --workspace` 全绿（G8）。
- `grep -rn "reqwest\|ureq" crates/` 期望 **0 命中**（tools/relaypair 面由 T3 建成后由其验证节承接，本任务时点该目录尚不存在）。
- `grep -c "usage_reporter" crates/aerofold-transport-relay/src/conn.rs` 期望 **≥1**。

### T5 择优评分实现（Rust controller 层）

画像: 性质=新增; 难度=集成; 领域词=[Rust, 择优, score, PathController, relay_penalty]
技能消费: [test-driven-development, rust-patterns, rust-testing, flash-model-code-discipline]

Interfaces: Consumes=C-E、`crates/aerofold-transport-quic/src/controller.rs`（PathController 六态与 promote/fallback 判定点）；Produces=`score.rs` 模块 + controller 判定消费 + （T6 落）quicprobe JSON score 字段。

步骤：
1. 新建 `crates/aerofold-transport-quic/src/score.rs` 实现 C-E 公式（逐字）；`mod score;` 挂入 lib/controller 模块树。
2. PathController 的 promote/fallback 决策点：在既有决策处引入 score 比较（保守集成：**保持既有切换触发条件不变**，score 作为比较基准写入决策日志/事件——若实文判定点存在双路径直接可比场景则消费 score 取优；两态都合法，执行者按实文选择并在代码注释标注所选态+台账记一行）。
3. 文档：`docs/architecture/p2p-direct-path.md` 常量表（:22 附近实文定位）加一行 `path_score` 公式与常量（relay_penalty=0.35、rtt 半衰 200ms），标 `[ADDED 2026-09-26 U-M2-08]`。
4. 单元测试（fixture=u01 实测值，出处 `.campaign/evidence/m2/u01-ws-relay-smoke.md`——5.54 @:78 J2 行；4.19 @:17/:19/:21/:23 echo 轮）：`path_score(5.54, rtt, false)` vs `path_score(5.54, rtt, true)` 在 rtt ∈ {10.0, 50.0, 200.0} 三采样点比值恒 = 1/0.65；`path_score(4.19, 50.0, false)` 心算期望 = 4.19×1.0×(200/250) = **3.352**（断言 `(x-3.352).abs() < 1e-9`）；rtt 单调性（rtt 越大 score 越小）与吞吐单调性各一用例。

验证期望：
- workspace `cargo test --workspace` 全绿。
- `grep -c "0.35" crates/aerofold-transport-quic/src/score.rs` 期望 **1**。
- p2p-direct-path.md 含 `path_score` 行（`grep -c "path_score" docs/architecture/p2p-direct-path.md` 期望 **≥1**）。

### T6 KI-019 guest 对称冻结 + quicprobe 扩展

画像: 性质=新增; 难度=判断; 领域词=[Rust, QUIC, freeze, quinn, KI-019, 双向流]
技能消费: [test-driven-development, rust-patterns, rust-testing, flash-model-code-discipline, systematic-debugging(故障时)]

Interfaces: Consumes=C-F、C-C（get_candidates）、`crates/aerofold-transport-quic/src/freeze.rs`（FREEZE=0x01/FREEZE_ACK=0x02、counts_match）、`controller.rs` 冻结晋升序（host 停写→FREEZE(last_seq)→guest drain-to-count）；Produces=guest 对称冻结语义 + quicprobe `--freeze-window-guest-write` + `relay-candidates` 模式 + known-issues KI-019 closed。

步骤：
1. 协议扩展（对称冻结）：host 冻结窗口内 guest 侧同样停写本地 QUIC 流（新写入转 relay 路径），drain 完成判定对称化（guest 侧维护与 host 对称的 count 校验——以 freeze.rs `counts_match` 既有形态为模板）。**默认不新增帧类型**（复用 FREEZE/FREEZE_ACK 双向语义）；若实文实现需要方向位区分 host/guest 发起的冻结而既有 9B 帧无保留位可用，允许帧体加方向位并**双端同发**（同步更新 p2p-direct-path.md 线格式节 + freeze.rs 编解码两侧 + 本任务测试）——**加方向位所致的帧长 +1 是本例外唯一许可的帧长变更；任何其他帧长变更一律停上编排者裁定**。
2. 文档三件：`docs/architecture/p2p-direct-path.md` 线格式节（:33-49 实文定位）补对称语义一句 + `docs/known-issues.md` KI-019 行状态 `open`→`closed` + 关闭理由（「2026-09-26 U-M2-08 落地 guest 对称冻结，验证=T6 用例+T9 真链」）。
3. quicprobe `pair` 模式加 `--freeze-window-guest-write`（C-F）：冻结窗口期间 guest 持续写本地流，产出 `guest_freeze_overflow_bytes` 字段（转 relay 字节数）。
4. quicprobe 新模式 `relay-candidates`（C-F ①）：消费 C-C `get_candidates` 替换 `--peers` 直注；输出 `"source":"rendezvous"`。Cargo.toml 需加 `aerofold-report = { path = "../../crates/aerofold-report" }` path 依赖（形态照 T3 步 1）。
5. quicprobe 末行 JSON 加 `"score"`（C-E：以本轮实测吞吐/RTT/是否 relay 代入）。
6. 单元测试：①对称冻结——晋升窗口内 guest 写不被丢且 drain 后字序一致（模拟双端流：host 写 A 段→冻结→guest 写 B 段→晋升→断言 A|B 序恒成立且 relay 前缀后无乱序）；②counts_match 对称用例；③`--freeze-window-guest-write` 下 `guest_freeze_overflow_bytes>0` 的构造性用例（内存对）。

验证期望：
- workspace `cargo test --workspace` 全绿。
- `grep -c "KI-019" docs/known-issues.md` ≥1 且该行含 `closed`（`grep "KI-019" docs/known-issues.md | grep -c "closed"` 期望 **1**）。
- quicprobe `cargo build --release` exit 0（tools/quicprobe 目录内）。

### T7 WS 闸面重评落地（server 小改 + wsprobe 六行）

画像: 性质=新增; 难度=集成; 领域词=[Go, session_offer, rate_hint, wsprobe, relay-limits]
技能消费: [golang-patterns, golang-testing, test-driven-development, flash-model-code-discipline]

Interfaces: Consumes=C-G、`server/internal/httpapi/relayoffer_handler.go`（pushSessionOffers 双推点；GET 面已有 RateHint 填充形态 :159-161 附近实文）、`server/internal/relayoffer/hint.go`（HintConfig）；Produces=推送载荷带 rate_hint + wsprobe 六行 + relay-limits.md 覆盖面更新。

步骤：
1. server：pushSessionOffers 构造 `OfferPayload` 处填充 `RateHint`——推送点调 `d.RelayQuota.EvaluatePair` 取 `(Left, Unlimited)` 喂 hint 计算（与 GET relay-offer 面同源），**三短路与 GET 面逐字同款（Degraded / nil quota / nil Hint → 0），EvaluatePair 失败或缺席时恒 0 且不阻断推送**（推送=通知面，永不因配额查询失败而停推）。默认部署 hint 关闭=0，行为等价零变化。配额执法**不前置**到推送面（编排者裁定 D-15：执法点维持 pair accept + relay-offer GET + relay-usage 记账；429 语义不进推送通道）。
2. server 表驱动测试两用例（具名，期望值钉法——litmus 补钉）：①hint 关闭（默认 env=0）→ 推送载荷 `rate_hint==0`（绝对值断言）；②hint 开启（env `AEROFOLD_RELAY_HINT_MAX_MBPS=100`）→ 推送载荷 rate_hint **== 同配置下 GET relay-offer 返回值**（同源等值断言，绝对值由 hint.go 计算链决定不手写）。键名以 OfferPayload json tag 实文逐字为准。
3. wsprobe：rendezvous 输出追加第六行 `RATE_HINT=<i64>`（C-G；值取自 relay-offer 响应解析，既有 decodeOffer 路径复用）。
4. `docs/architecture/relay-limits.md` 「挂 U-M2-08」全部出现点（基线实测 2026-09-26 = **2 行**：:31 覆盖面表行两格 + :59 另一表行「…pushSessionOffers，有 DB 可查账）的配额闸挂 U-M2-08」——闸口 FINDING 2 修正归因）：:31 两格改为「rate_hint 已填充（U-M2-08）；配额不前置执法——执法点维持三处（pair accept/relay-offer GET/relay-usage 记账），D-15 裁定」；:59 行同改（配额闸=不前置执法，D-15）；:33 尾注（现文=「> WS 推送面盲区诚实登记：闸面设计随客户端 relay-usage 上报闭环一并裁定（单侧闸=半覆盖语义，R2-A9）；详见 plan §0 挂起表与 C.12 覆盖面注记。」）整行替换为「> WS 推送面裁定（2026-09-26 U-M2-08，D-15）：推送面已补 rate_hint 填充；配额不前置执法——执法点维持 pair accept / relay-offer GET / relay-usage 记账三处。」。另 `grep -n "盲区" docs/architecture/wire-contract-relay.md` 命中处同批更新（无命中则不动）。

验证期望：
- G8 Go server 全绿（含新两用例）。
- `grep -c "RATE_HINT" server/cmd/wsprobe/rendezvous.go` 期望 **≥1**。
- `grep -c "挂 U-M2-08" docs/architecture/relay-limits.md` 期望 **0**（基线实测 2026-09-26 = 2 行：:31 表行与 :59 表行，两处均在步 4 编辑清单内）。
- `wire/vectors/session_offer.json` note 的「挂 U-M2-08」字样（基线实测 2026-09-26 = 1 处）：更新为「U-M2-08 已填充，执法点见 relay-limits.md」——该文件为金样，除 note 字符串外禁改；改后 `grep -c "U-M2-08" wire/vectors/session_offer.json` 期望 **仍 =1**。

### T8 UI 接线与假设清算（client/ 三子任务；T8a→T8b 串行（rest.ts 共享面），T8c 独立可与两者并行——§5 裁定）

#### T8a WS 真事件消费 + 心跳 + rest.ts 封装

画像: 性质=新增; 难度=集成; 领域词=[TypeScript, ws.ts, 心跳, relay-offer, flow.mjs]
技能消费: [flash-model-code-discipline, test-driven-development(条件性——仓有 vitest 才适用)]

Interfaces: Consumes=C-I/C-J、契约 §4.1/§4.2（ws.ts 现消费 16 mock 事件的事件映射表 `client/src/lib/api/ws.ts` :130 附近实文）；Produces=心跳、`connect.session_offer` 等真事件消费、C-J 两封装、flow.mjs 参数化。

步骤：
1. ws.ts：加心跳（C-I 定案形态：应用层 `{"type":"heartbeat"}` 文本帧 15s——无需执行时再选型）；事件映射表扩展消费真服务端信令事件（`connect.session_offer` 载荷八字段——**字段名与个数以 `server/internal/relayoffer/service.go` OfferPayload 实文为准；T7 只填充 rate_hint 值不改载荷形状，故 8 字段口径 T7 前后一致**；既有 16 mock 事件映射保留，真/mock 事件按 type 名自然分流）。**handler 最小交付物（litmus 钉）**：解析载荷并写入前端 store 的 relay-offer/session 状态位（供 T8b consent 弹窗与降级确认 UI 消费）——空 handler 不算交付。
2. rest.ts：加 C-J 两封装（复用既有 fetch 封装与 401 自愈路径）。
3. `client/e2e/flow.mjs` 真模式（env `FLOW_MOCK=0`，`FLOW_BASE` 参数化默认保持 `http://127.0.0.1:8091`）。前提勘正（闸口 FINDING 5 实证）：现文件**已有**单设备 registerDevice（:28-40）、wsAuth/openWS 的 device.auth Ed25519 验签链（:46-66/:86-116）——**复用禁重写**。真模式四件工作项：①注册面扩展为**双设备**（sender/receiver 各一身份——现有 registerDevice 逻辑参数化复用两次，**node 侧双身份均在内存隔离（独立对象各自持 Ed25519 密钥对与 token），不落盘不共用**）；②receiver 侧 WS 接入复用既有 wsAuth/openWS 链（现仅 sender 用）；③receiver 侧 accept/reject=flow.mjs 内联 fetch 直调 POST `/api/v1/sessions/{id}/accept|reject`（**不依赖 T8b 产物**——.mjs 不能 import rest.ts；accept body=空、reject body=`{"reason":"..."}`，与 C-J 同款；现 `/__mock/consent` 调用仅 mock 模式保留）；④receiver WS 在线维持=应用层 `{"type":"heartbeat"}` 15s（C-I 同形态，node 侧独立实现）。
4. `npm run lint && npm run build` 绿；若仓有前端单测形态（vitest 等）按 package.json scripts 实文跑；无则 lint+build 为准。

验证期望：
- `grep -c "HEARTBEAT_INTERVAL_MS" client/src/lib/api/ws.ts` 期望 **≥2**（声明+使用；恰 1=dead code）。
- `grep -c "getRelayOffer\|getRelayUsage" client/src/lib/api/rest.ts` 期望 **≥2**。
- `grep -c "FLOW_BASE" client/e2e/flow.mjs` 期望 **≥1**；`grep -c "heartbeat" client/e2e/flow.mjs` 期望 **≥1**。
- lint+build 全绿。

#### T8b onboarding 真实连接流程 + consent 真路径

画像: 性质=新增; 难度=集成; 领域词=[React, onboarding, consent, 设备注册, 真服务端]
技能消费: [flash-model-code-discipline, verification-before-completion(§6 表计数判据实跑)]

Interfaces: Consumes=rest.ts 既有 register/prepare/pair 封装 + C-J；Produces=Onboarding 组件真实连接面板（`client/src/components/ui/Onboarding.tsx`——轮 1 审查 F5 实测定位于 components/ui/ 非 screens/）、awaiting-consent 真路径（receiver 侧收到 session_offer→accept/reject 走真 REST）、`/__mock/*` 三封装仅在显式 mock 模式可用。

步骤：
1. onboarding：`client/src/components/ui/Onboarding.tsx`（T1 合入后实文定位）「连接服务器」步骤接真实流程——服务器地址输入（dev 默认 `http://127.0.0.1:8091` 即 vite proxy；**地址持久化=跟随组件现状的存储机制，组件现状无持久化则 dev 会话内存即可**，台账记一行所选形态；校验规则=URL 形态非空校验取简）→ `GET /api/v1/health` 探测（**免鉴权健康端点；注意根路径 `/healthz` 是容器探针、不经 /api 代理也不在契约——闸口 FINDING 1 实证**；探测失败的 UI=输入框错误提示态，不重试不阻断再编辑）→ 走既有设备注册封装 → 成功进下一步。
2. consent：新增 `acceptSession(sessionId)`/`rejectSession(sessionId, reason)` 两封装（**rest.ts 现无此二封装——POST `/api/v1/sessions/{id}/accept|reject`，轮 1 审查 F9 实证；body 形状见 C-J**）；弹窗组件文件=`client/src/components/session/AwaitingConsentDialog.tsx`（实存，checklist §2-2 同锚）；其三 data-demo 按钮保留（demo 模式专用，`?demo=N` 才挂载），新增真路径按钮组：真 session_offer 事件到达即弹窗，accept/reject 调新封装；`postConsent`（/__mock/consent）仅在 mock 模式分支可达（以「地址是否指向 mock」或显式 dev 开关判定，实现取简，台账记一行所选形态）。
3. 简化假设清算表落档：`docs/runbooks/u-m2-08-ui-integration-checklist.md` 在主干合入后为可写文件——文末追加「§6 U-M2-08 清算记录」表，8 项假设逐行（权威=合入后的 checklist §3 编号 1-8）。表头字面模板：`| 假设 | 处置(已清算/移交) | 落点或触发器 |`（分隔行用 `|---|` 形态与文件既有表一致）。已清算=1(token JWT 自愈验证留 T9)、2(在途扩展→T2)、3(心跳→T8a)、8(onboarding→本任务)；移交=4(体检族→M3+，KI-020 顺带验证在 T9)、5(进度/续传→引擎程序)、6(a11y→T8c)、7(静态屏 57→M3 接收端)。
4. mock 面（client-mock）不删除（mock 开发流保留）；其 registry 行更新已在 T1 步 3/T2 落。

验证期望：
- `grep -c "healthz" client/src/components/ui/Onboarding.tsx` 期望 **≥1**。
- `grep -c "acceptSession\|rejectSession" client/src/lib/api/rest.ts` 期望 **≥2**。
- checklist 文件含 `§6 U-M2-08 清算记录` 1 处，且该节表行恰 9（表头 1+假设行 8）：`sed -n '/§6 U-M2-08 清算记录/,$p' docs/runbooks/u-m2-08-ui-integration-checklist.md | grep -c "^| "` 期望 **9**。
- lint+build 绿。

#### T8c a11y 开关 33 处

画像: 性质=新增; 难度=机械; 领域词=[TypeScript, a11y, role switch, aria]
技能消费: [flash-model-code-discipline(纪律 5 Edit 唯一性——33 处近似 span 最高危), verification-before-completion]

Interfaces: Consumes=af-switch 装饰 span 集合（轮 1 审查后实测 2026-09-26 @line/ui-slice：`git grep -o "af-switch" -- client/src | wc -l` = **37**，其中 app.css 4 处为 CSS 选择器、**JSX 实例 33 处**，分布于 CloudScreen/ReceiveScreen/ReceiverSettingsScreen/SettingsScreen 四屏——checklist §3-6 的「×33」总数与实测一致，其分屏拆数与实文有出入，以实测枚举为准）；Produces=装饰 span→`role="switch"` + `aria-checked` + 键盘可操作（Enter/Space 切换，tabindex）。

步骤：
1. 定位：`git grep -o "af-switch" -- client/src` 枚举（期望 4 屏文件+app.css），JSX 实例数 33 记台账——若实测≠33（T1 合入基线漂移），按实测数执行并记 Ruling，判据随之改为实测数。
2. 每处：`role="switch"`、`aria-checked={String(布尔态)}`、`tabIndex={0}`（React JSX camelCase）、`onKeyDown` 处理 Enter/Space。**禁止改视觉样式**（hifi 保真不动；app.css 的 4 处选择器不改）。
3. lint+build 绿；若组件有快照/视觉回归形态按实文跑。

验证期望：
- `git grep -o "role=\"switch\"" -- client/src | wc -l` 期望 **≥33**（基线=0）。
- CSS 哨兵（litmus 改判据）：`git diff main -- client/src/app.css` 期望**空输出**（CSS 面未被误改；行级计数歧义不用 grep）。
- lint+build 绿。

### T9 真链路验收执行（ECS + 演示）

画像: 性质=操作; 难度=判断; 领域词=[ECS, 真链路, 判据, 演示, 隧道]
技能消费: [verification-before-completion, systematic-debugging(FAIL 分诊), web-gui-tester(UI 人证轨辅助——录屏/OS 级隔离仍人工)]

Interfaces: Consumes=T3 relaypair、T4 上报、T5/T6 quicprobe、T7 wsprobe 六行、T8 UI、tools/m7/m7-snapshot.sh + tools/m7/m7-judge.sh（u07 工具资产，合法外部指针）；Produces=`.caliber/exec/2026-09-26-u-m2-08-real-link-integration/raw/` 判据件 + 演示录屏 + 判分总表。

前置部署操作（编排者授权已含于本 plan——ssh 只做本清单所列动作）：
- **本机重建工具件（含本单元改动，轮 1 审查 F14）**：`cd server && go build -o wsprobe.exe ./cmd/wsprobe`（含 T7 六行）——本单元一切 wsprobe 轮用此新件，禁用旧构建或 ECS 侧旧 wsprobe-linux（旧件无 RATE_HINT 行=T9-4 假红）；若需 ECS 侧跑 wsprobe 则同步重部 wsprobe-linux。relaypair（T3）/quicprobe（T6）为本地工具，构建产物即用，不进 ECS。
- 部署 server 小改（T7）：照 `docs/runbooks/relay-operations.md` 部署链（rsync 嵌套/MSYS 路径/长 heredoc 三陷阱按 learnings 2026-09-22 规避）；改后 healthz 断言 + `/metrics` 基线采样（六指标在场，created/leg_bytes 读取留底）。m2relay/crates 无部署面变更。
- 隧道：`ssh -N -L 8091:127.0.0.1:8080 ecs-prod` 后台保持（演示期间全程存活——断连重开即可，判据不受影响，控制面判据以请求-响应为准）。
- **控制面/数据面边界钉（轮 1 审查 F4，实测公网 /api/* 404）**：一切 `/api/*` REST 与 rendezvous 控制面走隧道基址 `http://127.0.0.1:8091`（wsprobe `--api http://127.0.0.1:8091`、relaypair `--report-url http://127.0.0.1:8091/api/v1`、C-C ReportClient base_url 同）；**公网边界只由数据面腿跨越**（relaypair 数据面 `--url wss://203-0-113-10.sslip.io/m2relay/pair`、quicprobe 竞速）。

判据清单（全部落盘 `.caliber/exec/2026-09-26-u-m2-08-real-link-integration/raw/`——开工先 `mkdir -p`；判分命令 Write 落盘后执行；每条判据带领域态断言，禁裸 exit 0；m7-judge.sh 的调用接口以脚本头部 usage 实文为准）：
1. **attach 三判据（关 u07 四断言 SUSPENDED）**：本机 wsprobe（新件）`-scenario rendezvous -api http://127.0.0.1:8091` 铸会话 → 本机 relaypair（C-D）`--url wss://…sslip/m2relay/pair` 双腿经公网 attach+小流；判据=tools/m7/m7-snapshot.sh before/after delta `relay_sessions_created_total≥+1`、`relay_leg_bytes_total>0`、relaypair 末行 JSON `bytes==N 恰等`、`host_attach==true && guest_attach==true`（close_code 为信息字段，不判）。**稳定性采样**：同参数连跑 3 轮全 PASS（本面非竞争路径，3 轮为采样而非 N≥10 竞态验收，理由记台账）。
2. **AC16 -post-path**：wsprobe 单设备模式三元组上报链 200（**既有形态出处=docs/plans/2026-09-25-u-m2-07-acceptance-matrix-plan.md §R1**，`-api http://127.0.0.1:8091`）。
3. **relay-usage 闭环**：relaypair `--report-url http://127.0.0.1:8091/api/v1 --token <JWT>` 跑轮（**JWT 来源=wsprobe rendezvous 五行之 TOKEN_A——host 设备 JWT，与 relay-usage host 角色执法匹配**）→ GET relay-usage 四字段 `used` 相应增长（`recorded:true` 首报+重放 `recorded:false` 幂等轮各一；响应 chunked 时判据改 curl 直跑（R2 fallback），relaypair 上报为链路证明非唯一路径）。
4. **闸面重评判据**：wsprobe rendezvous 第六行 `RATE_HINT=` 在场（默认部署=0 值断言）；GET relay-offer `rate_hint` 与第六行值一致。
5. **择优评分**：quicprobe `relay-candidates` 模式真链一轮（候选面经隧道 `--api http://127.0.0.1:8091`——**SG 未放行则 UDP punch 面继续降级口径：该模式候选含 relay 候选即可跑通，punch 成功率不属本单元判据**）；末行 JSON `score` 字段在场且 `score>0`；`--freeze-window-guest-write` 本地内存对构造轮 `guest_freeze_overflow_bytes>0`。
6. **KI-020 顺带验证**：ECS 内 diag checks quick POST（peer_device_id=自设备）后 5 分钟内 GET status——completed 则记录并将 KI-020 收窄（不强制关闭）；仍卡驻则 KI-020 维持 open 附本轮实录。
7. **UI 演示双轨**：隧道+`cd client && npm run dev`（浏览器双窗口=发送端+接收端——**设备身份隔离必备：双窗口共享 localStorage 单一 Ed25519 身份键，必须用 incognito 窗口/独立 profile/第二浏览器之一隔离，否则两窗同 device_id 配对必挂**）；脚本轨=`FLOW_BASE=http://127.0.0.1:8091 FLOW_MOCK=0 node client/e2e/flow.mjs` 全链 PASS——**真模式终态断言=会话状态机推进到 accepted/connecting（数据面前置态；engine 数据面不在本单元，completed 仅 mock 模式适用）**。录屏轨=双窗口演示录屏 ≥90s（配对→consent→状态推进→降级确认 UI 事件若真触发则实录，若不触发则以 quicprobe 轮的 relay 面证据补降级链证明）。
8. **心跳存活判据**：演示 WS 连接 >50s（>45s 判死线）仍在线——`GET /api/v1/devices/{id}/presence` 返回 **HTTP 200 且响应体在线字段为真**（ECS 内或隧道 curl，{id}=本轮 sender 的 device_id，device_id 不属 G3 脱敏闭集可入证据；响应字段形态以 handler 实文为准）或 UI 端 store 状态实录。

验证期望：
- 判分总表（tools/m7/m7-judge.sh 七列参数化形态）≥8 行判据全 PASS；任何 FAIL 走分诊协议：先复核期望值推导（learnings 规则 E），再裁定改实现或改判据，改判据必须台账留痕。
- raw/ 每轮 `.out/.err` 齐全；G6 扫描（32-hex/TOKEN 真值）0 命中。

### T10 收尾（evidence + gate + merge）

画像: 性质=文档; 难度=集成; 领域词=[evidence, gate, CI, 登记, merge]
技能消费: [finishing-a-development-branch(merge 前全量绿+合并结果上重跑测试语义), code-review(全分支双轴独立审查), verification-before-completion]

**执行席裁定（litmus 仲裁 G4 矛盾）：本任务整体由编排者主线程 inline 执行——G4「coder 不 push（编排者统一 push）」的 push 动作归属本任务，coding-forge 派工面止于 T8/T9 支持性产物；coder 执行到 T9 产物齐备即停，T10 不派工。**

步骤：
1. `.campaign/evidence/m2/u08-integration.md`（gate 锚，七节惯例照 `.campaign/evidence/m2/u07-acceptance-matrix.md` 实文小节名：交付面方法/判据实录+raw 指针/V 表核销/G4G6 扫描/挂起移交表/执行期偏差/收口声明——「V 表」=判据逐条核销表，形态照 u07 实文）。
2. 登记表：KI-019 closed（T6 已落）；KI-020 按 T9-6 结果处置；`docs/TODO.md` 新增/刷新行（公网 /api/* 部署收口项+SG 催办同批、客户端上报重试策略挂起、relaypair/quicprobe 工具资产行）；learnings 候选（新陷阱按四层路由判定）。
3. CI 取证：分支 push → `gh workflow run server-ci.yml --ref 2026-09-26-u-m2-08-real-link-integration`（server/ 有 T7 改动必须跑；T1 的 client/ 不在 CI 范围，client-mock 独立 module 不在 CI——本地基线绿即门）→ 三 job 绿；main merge 后同法（push 未触发则 dispatch 补跑——u-m2-03 lessons）。flaky 项 TestWSInboundDeviceOnlineTouchG1 重跑即绿口径（docs/TODO.md 2026-09-25 行）。
4. result 五行包 `.campaign/program/U-M2-08-result.md`（五行为：`verdict: pass|fail|concerns` / `结论:` ≤3 行 / `证据:` 文件指针清单 / `实测:` 预测 vs 实际可空 / `ruling:` 新增 ruling 清单可空——形态照 `.campaign/program/U-M2-07-result.md`）→ `program.py gate`（全命令见验证期望）→ **gate PASS 后** `git checkout main && git merge --no-ff 2026-09-26-u-m2-08-real-link-integration` → push → main CI 取证。**gate FAIL 分支：按分诊协议处置后重跑 gate；merge 只允许发生在 gate PASS 之后**。

验证期望：
- gate 锚文件在（`test -f .campaign/evidence/m2/u08-integration.md`）且七节齐全（grep 七节标题）。
- `python C:/Users/Administrator/.zcode/cli/plugins/cache/campaign-suite/campaign/0.5.0/tools/program.py gate --program .campaign/program/aerofold-m2.yaml --unit U-M2-08 --ledger .campaign/program/aerofold-m2-ledger.jsonl` → PASS。
- main CI run 三 job 绿（run id 记台账）。

## 5. 执行编排预分配表

ENGINE_PATH = coding-forge（代码主导）——按 plan-drafting 规则本表免产，角色分配由 coding-forge 承担；仅钉两条编排裁定：①T9 为「操作+判断」混合任务，主线程 inline 执行 + 独立审查席补审（判据裁定需全上下文）；②T8 三子任务为独立 dispatch 单元（caliber:coder），T8a/T8b 有 rest.ts 共享面——T8b 在 T8a 合入后开工（串行），T8c 独立可并行。

## 6. 风险登记

| # | 风险 | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|---|
| R1 | merge 冲突超预期 | T1 步 1 冲突超出预期四面（.gitignore/INDEX.md/DRIFT-LOG/contract） | T2 基线失真 | 高（merge --abort） | 前三者并集保留、contract 取 main 侧；冲突清单超这四文件 → 停，编排者裁定 |
| R2 | 手写 HTTP 客户端遇 chunked/重定向 | T4 响应解析 | 上报链红 | 高（显式失败） | 显式 Protocol 错误+脚本层 curl fallback（T9-3 可用 curl 直跑判据，relaypair 上报为链路证明非唯一路径） |
| R3 | 隧道中断 | 演示中 ssh 断连 | UI 判据红 | 高（重开隧道） | 控制面判据逐请求独立；录屏中断则重录 |
| R4 | server 部署轮引入回归 | T7 部署后 | 生产中继面 | 中（回滚=重部上一镜像形态） | 部署后 healthz+metrics 基线断言先行；G2 全量测试门在前 |
| R5 | reconcile 门红（T1 merge 契约分叉未对齐，或 v1.1 编辑破行） | T1 步 5 / T2 步 3 红 | mock 对账门 | 高 | T1 步 3 已前置行数对齐（wantRESTLines 32）；仍红 → 停，编排者裁定 |
| R6 | quinn 冻结对称化引入传输回归 | T6 后 cargo 全绿但真链行为漂移 | QUIC fast-path | 中（git revert 单任务 commit） | T9-5 真链轮兜底验证；fast-path 既有 14 轮矩阵形态可复跑 |
| R7 | npm install 在 main worktree 首装失败（node 版本/lockfile） | T1 步 4 | T8 全阻 | 高 | node v24.13.0 实测在；失败读 ERR 首行归因，lockfile 问题回 UI worktree 复现对照 |
| R8 | 延期决策：客户端 relay-usage 上报重试策略未定 | — | 无（通知语义） | — | 触发=生产客户端接入批（挂起项⑤） |

## 7. 技能消费裁定节（工序 4 彩排回写，2026-09-26）

litmus Phase 2 建议 13/14 路由条目落位 + 弃用 4 项，编排者逐条裁定如下（**预绑定语义=默认消费；dispatch 边界偏离须记 ledger Ruling，终审闭环核查**）：

| 任务 | 彩排建议 | 裁定 | 理由 |
|---|---|---|---|
| T1 | resolving-merge-conflicts + flash-model-code-discipline + verification-before-completion | 全采纳 | 冲突五步/编辑防呆/判据实跑对号 |
| T1 | finishing-a-development-branch | **改判 T10**（弃用于 T1） | 该 skill=分支收尾决策菜单；T1 源/消息/冲突策略已由 D-16 钉死无决策点，且其删分支/pull 步骤未授权 |
| T2 | contract-first + flash-model-code-discipline + verification-before-completion | 全采纳 | 契约变更协议（先权威后消费方）正对 C-H 次序；纪律 5/6 防契约金样整文件重写 |
| T3/T4/T5/T6 | test-driven-development + rust-patterns + rust-testing + flash-model-code-discipline（+systematic-debugging 条件性） | 全采纳；**TDD 消费=测试先写先红的次序微调**（三用例先行，实现随后），不违任务 Interfaces | 行为代码 Iron Law 适用；float 断言/枚举建模/读-验-改逐条命中 |
| T7 | golang-patterns + golang-testing + test-driven-development + flash-model-code-discipline | 全采纳 | 表驱动模板即 hint 开/关两用例形态；「逐字同款」复制前读实现 |
| T8a/T8b | flash-model-code-discipline + verification-before-completion（TDD 条件性） | 采纳（T8a TDD 条件=仓有 vitest 才适用，否则 lint+build 为门） | 嵌套结构编辑防呆+复用前读实现 |
| T8c | flash-model-code-discipline + verification-before-completion | 全采纳 | 纪律 5 Edit 唯一性=33 处近似 span 误匹配的唯一防线；哨兵判据实跑 |
| T9 | verification-before-completion + systematic-debugging + web-gui-tester | 全采纳；web-gui-tester 限 UI 人证轨辅助（黑盒循环+截图），录屏与设备隔离的 OS 级动作仍人工 | FAIL 分诊=规则 E 的方法论来源；测试中禁改码与实现任务互斥→仅人证轨 |
| T9 | golang-testing、docker-patterns | 弃用 | T9-2 是执行既有 wsprobe 形态非编写 Go 测试；部署链被权威钉死零编写面 |
| T10 | finishing-a-development-branch + code-review + verification-before-completion | 全采纳 | merge 前全量绿+合并结果上重跑；全分支双轴=终审前哨；gate/CI 绿后才落收口声明 |
| 全局 | code-review（全局清单补入） | 采纳为**逐任务独立审查席方法论**（G7）：以「上一 commit 为 fixed point、本 plan 任务块为 spec」跑双轴 | 实现者≠审查者分席缺省的落点 |

关键注入点（Phase 2 结论采纳）：T8c/T2 的 flash-model-code-discipline 纪律 5/6（Edit 唯一性/禁整文件重写）、T9 的 systematic-debugging 根因先行分诊——此三处为弱执行者最可能翻车位，dispatch brief 必须指令化注入。
