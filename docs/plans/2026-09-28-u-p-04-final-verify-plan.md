# U-P-04 最终复验 plan（caliber ML · aerofold-proof 单元 6/6）

> program=.campaign/program/aerofold-proof.yaml；分支=2026-09-28-u-p-04-final-verify；
> 基线 main=0277ecd（U-P-03 已合）。目标=程序级收口：run_all 真模式归档+一键复验 runbook+CONTEXT/SRS/架构单页同步+人工项清单呈用户。

## §1 对齐快照（选材侦查实证，2026-09-28 深夜）

1. **KI-018 电池基线日 3 已录**（侦查期副产物，raw/ki018-day3-*）：①schannel 切（exit 35/000/0.14s 惯常形态；首跑遇 DNS 瞬时抖动 exit 6 重跑即复形——如实记录）②PQ rustls 产品面绿（live_smoke 1 passed+[live-loop] PASS）③Go 1.27.1 绿（wsprobe diag VERDICT=PASS）。与基线日 2 形态一致=过滤器稳定。
2. **run_all 真模式**：acceptance/run_all.py --out 单开关（无模式参数——三态由探针自判）；上轮档 U-P-01 last-run 36 行=PASS14/ENV21/IMPL1；本轮全跑归档三态汇总+与上轮 diff。
3. **CONTEXT.md 漂移三处**（67 行，逐字核对）：①:22 SRS 注 v0.9（实为 v1.4）②:49 iroh 行「选定的 P2P 引擎」陈旧（R15 方向 A 已弃用，现=自研 QUIC/relay）③:67 铁律段空（「待工程主补充」）——本批补三条实证铁律。
4. **架构单页**：四页（p2p-direct-path/relay-limits/wire-contract-relay/wire-contract-transfer）无 iroh 残留；**TLS/PQ 面无单页**（tls_pq.rs 共享装配+KI-018b 终局归因为域当前真相，缺架构落档）。
5. **SRS 漂移核对**：v1.4 版本头在位；裁定纪律=SRS 为需求源不 casually 改（FR-6.16 判例）；本批只核对不改正文（发现阻断性漂移才呈用户）。
6. **CI**：client-smoke run 36401815020 in progress（U-P-03 merge 触发，client/** 全五段）；绿后为程序末笔 CI 凭据。
7. **人工项清单**（程序内外延后档盘点）：bundle 安装冒烟（Win 用户视角装-跑-传+dmg Gatekeeper 右键打开）、真跨 NAT strict punch（Win↔macmini）、IPv6 公网（带宽未开通）、阿里云工单回复跟进。

## §2 GC（红线）

- G4/G6 显式路径 add；`.campaign/` `.caliber/` 不入 git；不碰 tools/count_loc.py；docs 面=编排者直笔（coder 本单元无需派——纯 docs+归档）；SRS 正文不动（阻断性漂移呈用户）；探测节制照旧（每客户端 ≤5 请求）。
- 台账每任务段一记。

## §3 Review Focus

- run_all 三态汇总与 last-run 逐行 diff：态翻转必须给归因（环境变化/实现推进），禁无解释漂移。
- CONTEXT 铁律三条：每条=「是什么」一行+权威链接（模板注释既有形态），禁长文。
- tls-pq 单页：域真相单页形态（现状/装配契约/环境事实/指针），[MODIFIED] 纪律不适用（新建）。
- 一键复验 runbook：每命令=可逐字复制执行+期望输出锚；与既有 runbook 零重复（链接不复制）。

## §4 契约矩阵

| 面 | 形状 |
|---|---|
| run_all 归档 | raw/run-all-day.txt（36 行表）+ result 引三态计数+与 U-P-01 档 diff 注 |
| CONTEXT.md | :22 版本注→v1.4；:49 iroh 行→历史注（R15 方向 A 弃用，指针 SRS §0.4）；铁律段三条：①新 TLS 消费点必须先 install_pq_provider()（公网入口键控 PQ 形态，指针 docs/architecture/tls-pq.md）②产品发送链装配=product_send_config（ack_timeout 90s，指针 send_engine.rs）③ACK 前置=.part fsync+SQLite commit 双落（指针 crates/aerofold-recv/src/partfile.rs） |
| docs/architecture/tls-pq.md | 新建单页：客户端 TLS 栈=aws-lc-rs provider+X25519MLKEM768 置顶 kx_groups（tls_pq.rs 单源）；装配契约（新 tungstenite/reqwest 消费点先 install_pq_provider——双 feature from_crate_features panic 坑）；环境事实（阿里云公网入口键控 ClientHello PQ 形态：PQ 客户端放行/非 PQ 切，三客户端维度实证）；指针 KI-018/018b+learnings 2026-09-28 |
| docs/runbooks/final-verify.md | 新建：六步一键复验（①workspace 测试=client-smoke 段一同命令②src-tauri 三闸③e2e loop+selfloop 判据④AC run_all+PASS≥10⑤live_smoke AEROFOLD_LIVE=1⑥KI-018 电池三探针+节制纪律）+期望锚+既有 runbook 链接（bundle-ops/relay-operations/e2e-three-network-matrix） |
| 人工项清单 | result 内呈用户四项（含操作指针） |

## §5 任务序列（全编排者；T1 已在侦查期完成一半）

- **T1 run_all 真模式**（后台进行中）：归档 raw/run-all-day.txt；三态汇总+与 U-P-01 last-run diff（态翻转逐条归因）。
- **T2 CONTEXT.md 同步**：§4 三处。
- **T3 tls-pq 架构单页**：§4 新建。
- **T4 final-verify runbook**：§4 新建。
- **T5 收口**：result 五行（含人工项清单四项呈用户）→ collect → gate（CI=client-smoke 36401815020 绿凭据+run_all 归档）→ push+merge → resume-note 终版（程序 6/6 完结形态+campaign 程序收口注）。

## §6 验证总纲

1. T1：run_all 36 行齐；三态计数与 diff 归因闭合；无新增 FAIL（FAIL=阻断呈用户不吞）。
2. T2-T4：三文件 diff 审（模板形态/链接活性/禁长文）；CONTEXT ≤120 行约束复核。
3. T5：client-smoke 36401815020 绿；gate PASS；merge 后无 CI 触发面（纯 docs diff 不触发 client-smoke/server-ci——如实记录）。

## §7 风险

- run_all 出现新 FAIL（环境漂移/真回归）→ 逐探针分诊：环境类如实记 ENV 漂移+归因；真回归=停止收口呈用户（程序末单元禁带病收口）。
- live_smoke/电池公网抖动（DNS 瞬时 exit 6 已遇）→ 单次重跑复形即录两跑；再败=记录环境面不硬凑。
- CONTEXT 铁律与代码未来漂移 → 表头「以代码为准」纪律既有。

## §8 skill 映射

彩排=caliber:plan-reviewer（本 plan）；执行=编排者（纯 docs/归档）；无 coder 槽（零代码 diff——如实：本单元无工作树代码修改）。

## §9 勘误表

- 彩排 FIX-FIRST（plan-reviewer 2026-09-28，agent_1f238427，四条全回写）：F1 P1 final-verify 步 1 原 `cd client/src-tauri && cargo test --workspace` 只测壳 79、crates 188 零覆盖——改 cwd=仓库根（client/src-tauri 为空 [workspace] 独立壳实证）；F2 P1 步 2-6 补逐 cwd 标注；F3 P2 tls-pq 时序区间收窄（0.09-0.14s 仅 schannel，rustls-ring 0.16-0.33s，LibreSSL/WSL 定性）；F4 P3 六步节首注 env 包装约定。
