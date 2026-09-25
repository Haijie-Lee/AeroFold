# U-M2-07 Plan — 三网验收矩阵与 M2 收口

> 单元：aerofold-m2 / U-M2-07（program 文件=.campaign/program/aerofold-m2.yaml U-M2-07 块；gate 锚=.campaign/evidence/m2/u07-acceptance-matrix.md 与该文件 gate 行逐字一致）。
> goal-drift 对照基准=.caliber/exec/2026-09-25-u-m2-07-acceptance-matrix/stage1-alignment.md（阶段 1 对齐快照：对照表 14 行+挂起裁定输入 7 项+决策点 10 项+前提 10 条全实证）。
> 引擎路由=coding-forge；预分配表免产。
> 单元分支=2026-09-25-u-m2-07-acceptance-matrix（基线=6624a90=U-M2-06 merge 后的 main）；全部产物在单元分支提交。

## §0 对齐快照

### 目标重推

M2 六单元（WS 中继数据面/rendezvous/契约/nat classify/QUIC punch fast-path/限速双闸）已各自 gate，本单元做**里程碑级收口**：在可执行网络环境上跑端到端验收矩阵（工具面已齐：wsprobe rendezvous 一键造会话五行 eval/quicprobe pair 末行 JSON/观测双 /metrics 面），把挂起项收口盘点（D20 裁决落地=唯一预期"配置裁决"产物；KI-018 复验；SG/KI-019/WS 盲区显式移交 U-M2-08），产出 M2 收口报告。一句话：**把六个绿灯拧成一个里程碑收口，红的地方如实点名**。

### 道层条款

- 价值排序：①生产面零污染（**配额面**生产库禁写——relay-usage POST 等人为写禁，业务流写=GC 白名单口径+§6 R7 登记；数据面零回归不改 hub/shaper/CREDIT）②证据诚实（skip/降级/不可达逐条登记，禁假绿；实录落盘不摘要转述）③可复现（每轮命令逐字落盘+raw 留存，第三方可重跑）④收口裁决可追溯（D20 裁决产物=ADR 编号件）⑤工具资产化（矩阵执行器/快照器落 tools/ 长期复用）。
- 不可妥协项：G4/G6 脱敏（sid/票值 %.8s；M2RELAY_TICKET_KEY/M2RELAY_TOKEN 真值与 32-hex 形态禁入 git/文档/证据/命令行回传——ECS .env 经 ssh 终端读取手动拷入）；本地 curl Schannel 必断**禁作判据**（口径=R2-B-R2-1 统一三句：本地 curl 禁判据/ECS 面判据 ssh 内执行/wsprobe·quicprobe 本机跑合法）；wsprobe rendezvous 重跑间隔 >60s（IP 维限流 20 次/60s，被拒也计数）；`docker compose up --build` 清空容器 logs→最终二进制部署后**一次性跑完全矩阵**（判据依赖 conn 日志）；ECS compose.override.yaml `!override` 静默吞 ports 变更→动 compose 前锁步检查；数据面零回归（`git diff main -- server/internal/relay/` 空+crates/ 空）。
- 失败的形状：最恶劣=矩阵红被粉饰成绿（证据假绿）/生产库被写脏；其次=判据不可复现（命令未落盘）；再次=D20 裁决无 ADR 凭证（下单元无法引用）。

### 开放决策点+裁定记录（编排者裁定，10 项）

1. **三网口径**：执行网集合={hairpin（ECS 自环经公网 sslip 完整 TLS 路径）/loopback-双地址（本机 127.x 双址）/ECS-公网中继（本机→ECS sslip）}；引用网集合={a-corp/a-cel/b-home=U-M2-01 标定档案（J1-J5+吞吐表），不重跑}。程序名「三网」=三执行网；引用网提供环境维度。真 NAT punch 补证=SG 放行后挂起项。
2. **执行顺序**：T0 工具面（编译+脚本）→T1 ECS 部署门→T2 矩阵执行（hairpin→loopback→公网中继，逐网 raw 落盘）→T3 D20 裁决→T4 收口盘点+报告→T5 证据+gate。
3. **wsprobe 复用**：rendezvous 场景为造会话发动机（五行 eval 直出 SESSION_ID/SID/HOST_TICKET/GUEST_TICKET/TOKEN_A）；ECS 旧版缺 -scenario→T0 重编译部署。
4. **证据形态**：t5-matrix.md 五段式平移（**u07-matrix.md 落点=.caliber/exec/2026-09-25-u-m2-07-acceptance-matrix/u07-matrix.md（R1-P3-5/B10 钉死）**=①方法与自检②判据逐字③轮次总表+档位小结④场景覆盖与挂起表⑤实录注记+全轮 JSON 附录；**raw/=同目录 raw/ 子目录（.caliber/exec/<本单元>/raw/，全文一口径）**）。
5. **D20 裁决产物**：docs/adr/ 新 ADR（**编号钉 ADR-0009，依据见 T3 步骤 1——R2-A4/B-R2-5 删「查实后取号」两权威残留**）；裁决=维持 5s 探针（依据=U-M2-01 J3 无衰减实证 a-cel 5.54=5.54/最紧 hairpin 3.99≥3.49+U-M2-06 挂起表触发器）；AEROFOLD_RELAY_ACCEPT_PROBE_SECONDS 默认 5 零配置 diff。
6. **M2 收口报告落点**：.campaign/evidence/m2/u07-acceptance-matrix.md 收口节（里程碑结论+挂起移交表+M3 输入）+docs/known-issues.md 与 docs/TODO.md 的 M2 相关 open 项盘点更新（同域登记纪律，R1-B12）。
7. **矩阵失败判据**：同形 FAIL×3→停+升级（t5 纪律）；单轮红→分诊（期望值复核→环境问题修环境/判据问题修判据留痕/实现问题=本单元预期零实现改动，若证实实现 bug 则升级编排者裁定是否扩单元范围）。
8. **SRS §8.3 裁剪**：适用性表入 plan §2（逐条：适用→纳入矩阵判据/不适用→排除+理由一行）；M2 中继面视角下 36 条中预计适用 ≤10 条。
9. **配额面验证方式**：写路径禁触 ECS 生产库——CI run 36131852884 integration 真库证据引用+ECS 只读 GET relay-usage 复验（读不写）。
10. **quicprobe 角色**：loopback 轮代表档复验=**selftest 1 轮+A1_r1 正常档 2 轮+FI_k1 故障档 1 轮（共 4 轮，与 T2 步骤 2 同一口径——R1-B2/P3-6 统一）**，非全 14 轮重跑（状态机本体已证）。

### 挂起项（收口裁定预览；逐项终裁在 T4）

| 项 | 预裁 | 依据 |
|---|---|---|
| D20 探针时长裁决 | 本单元收口（ADR） | U-M2-01 J3 无衰减+测量程序在案 |
| KI-018 中继通道 | 本单元复验收口 | 矩阵执行即复验 |
| SG 3478/3479/udp | 移交+里程碑级残余升格 | 连续四单元用户侧未放行（实时复证双超时） |
| KI-019 guest 冻结 | 移交 U-M2-08 | 双向流数据面前置 |
| WS 推送面双盲区 | 移交 U-M2-08 | 客户端上报闭环后闸面重评 |
| rx 8MiB/s shaper | 维持（数据佐证后终裁 T4） | 三网 dl 汇聚 ≈5.5Mbps≪67Mbps |
| U-M2-02/03/05 其余挂起行 | T4 逐项盘点 | 各 result 挂起表 |

### 前提清单（阶段 1 全实证）

1. ECS 可达：`ssh ecs-prod` 直通；compose 六容器在跑（m2relay Up 23h/server healthy）；healthz ok。
2. ECS wsprobe=09-23 旧版缺 `-scenario`（源码已含 rendezvous 场景，锚=wsprobe -h 的 scenario 旗标 grep——R1-B14 删行号）→T0 重编译。
3. 本地 quicprobe debug+release 双份在场（tools/quicprobe/target/）；本地 wsprobe 无 exe（go 1.27.1 可编译，GOCACHE 纪律）。
4. SG 3478/3479/udp 公网双超时（实时复证）→公网 STUN classify 补证继续挂起。
5. 本地 curl 对 sslip 域 http_code=000（Schannel 必断）→**本地 curl 禁作判据；wsprobe/quicprobe 本机跑合法**（内部 HTTP 栈非 Schannel）——ECS 面判据 ssh 内执行（R1-B4 三口径统一，GC 同步）。
6. wsprobe 限流：IP 维 20 次/60s（被拒也计数）→轮间 >60s。
7. ECS compose.override.yaml git 外件 `!override` 静默吞 ports→T1 部署前锁步检查步骤。
8. m2relay 指标=m2relay 私有 registry :9094（容器 loopback 发布）；server 指标=:8080/metrics（同 API 口）——抓取先例=手工 curl+目测，本单元 T0 落快照器脚本。
9. token 链：wsprobe rendezvous 自含铸造（TOKEN_A 五行直出）；m2relay 部署态 token 真值在 ECS server/.env（ssh 终端读取手动拷入，禁落盘；R1-B17 删悬空 E4 标签）。
10. 数据面零回归锚：`git diff main -- server/internal/relay/ crates/ tools/quicprobe` =空（本单元唯一预期 Go diff=cmd/wsprobe 无改动+tools/m7/ 新增脚本+docs/）。

## Global Constraints

- 本 plan 唯一权威；与 stage1-alignment.md 冲突以本文件为准（偏差记 §8）。
- **生产面零污染（R1-P2-1 校正）**：8080 写路径仅限**矩阵编排的合法业务流**（register/pair/accept/diag checks——rendezvous 自含）；**relay-usage POST 与人为构造写请求禁在生产 ECS 执行**（配额面写证据=CI run 36131852884 真库引用）；矩阵副作用=device 表测试行累积（引 u03 先例判「dev 数据无需动作」，登记 §6 R7 免清理）。
- G4/G6：sid/票值 %.8s；M2RELAY_TICKET_KEY/M2RELAY_TOKEN 真值+32-hex 形态禁入 git/文档/证据/回传命令行（G6 三重扫描收尾执行）。
- 数据面零回归：`git diff main -- server/internal/relay/ crates/ tools/quicprobe` =空；workspace 测试零红。
- 判据真实性：本地 curl（Schannel）禁作判据；wsprobe/quicprobe 本机跑合法；ECS 面判据 ssh 内执行（R1-B4 统一口径）；实录当场落盘（禁摘要转述——U-M2-04 R-证据实录纪律）。
- commit 时点：每任务验证通过立即 commit；显式路径 add 禁 -A；不 push（T5 编排者统一 push+CI 取证）。
- 锚定：文本锚/命令逐字，禁绝对行号（SRS §8.3 条目号=语义锚合法）。

## §2 SRS §8.3 适用性裁剪表（36 条→矩阵判据）

| AC | 适用裁定 | 理由/判据落点 |
|---|---|---|
| 3 服务端零存储+重启续传 | 部分：零存储快照适用 | 磁盘/内存快照无文件字节（ECS df+du+m2relay 零落盘审计——日志面 grep）；重启续传属客户端面（M3）排除 |
| 14 中继带宽占比 ≤15% | 数据引用 | 无端到端客户端流→占比不可测；引用 u01 容量归属结论（ECS 出口帽）+06 配额面为控制手段 |
| 20 打洞超时预算 ≤12s | 引用 | U-M2-05 状态机时序常量实证（PUNCH_WINDOW 3s+HANDSHAKE 5s+FPX 5s 预算链）+quicprobe 代表档 |
| 30 中继速率探针必做性 | 引用+配置位 | D20 裁决 ADR（T3）+AEROFOLD_RELAY_ACCEPT_PROBE_SECONDS 在场=可证伪配置位 |
| 36 降级不改授权语义 | 引用 | relay-offer 13 态门槛与授权链同源（U-M2-03）+06 配额 429 语义=授权面扩展，契约一致已证 |
| 16 链路可见性 | 部分 | wsprobe -post-path/-measured-mbps 上报链实证（rendezvous 兜底实测）——UI 面排除（M2 发送端 MVP 域） |
| 21 对称 NAT 双端/22 UDP 全封 | 排除 | 真双机不可得（SG 挂起）——挂起表登记补证触发器 |
| 其余 28 条 | 排除 | 客户端/收端/UI/IPv6 域（M3/M5 里程碑）——本单元为中继面收口（R1-P3-1/B1：点名 8 条+兜底 28=36） |

## §3 运行上下文

- Go 命令 cwd=server/ 且 `export GOCACHE=F:/workspaces/AeroFold/.gotmp/.gocache`；Rust 面 quicprobe 用既有 target/ 产物（若需重编译：直调 C:/Users/Administrator/.rustup/toolchains/stable-x86_64-pc-windows-msvc/bin/cargo.exe——火绒 shim 绕行先例）。
- ECS：`ssh ecs-prod`；部署面 /opt/aerofold/server；公网 https://203-0-113-10.sslip.io（Caddy TLS）；ECS 面判据 ssh 内执行；本地 curl（Schannel）禁判据、wsprobe/quicprobe 本机跑合法（R1-B4）。
- 限流节拍：wsprobe rendezvous 轮间 >60s——**matrix-design.md 排程内置 sleep 61**（覆盖 hairpin 与公网全部 rendezvous 轮，R1-B3）；本单元无自动执行器（手工步骤照排程）。
- CI：integration 真库为配额面证据源（run 36131852884 已绿引用）；本单元分支收尾照常 workflow_dispatch 取证（回归面）。

## §4 任务块

### T0 — 工具面准备+矩阵设计件

画像: 性质=配置; 难度=集成; 领域词=[wsprobe 重编译, 矩阵执行器, 指标快照器, 适用性裁剪]
技能消费: verification-before-completion

步骤：1. 本地构建 wsprobe（linux/amd64 交叉：`GOOS=linux GOARCH=amd64 go build -o wsprobe-linux ./cmd/wsprobe`，cwd=server/）+本地 windows exe（`go build -o wsprobe.exe ./cmd/wsprobe`）+**本地 m2probe exe（fresh-F1：公网轮小流本机跑的唯一生产点）**：`cd tools/m2probe && go build -o m2probe.exe ./cmd/m2probe`（.gitignore 已有该 exe 先例——R3-A9 同款独立 module 口径）+.gitignore 补三行 `server/wsprobe-linux`、`server/wsprobe.exe`、`tools/m2probe/m2probe-linux`（R1-P3-2+litmus-C7：构建产物禁误 add，沿既有 exe 先例）。2. 新建 tools/m7/m7-snapshot.sh（指标快照器；**运行位置=本地 Git Bash、内部 ssh 包裹抓取（R1-P3-4 钉死唯一形态）**：`ssh ecs-prod 'curl -s 127.0.0.1:9094/metrics'`（9094 宿主 loopback 发布=宿主 127.0.0.1 可达）与 `ssh ecs-prod 'curl -s 127.0.0.1:8080/metrics'`（server :8080 同理）→grep 指标名清单（relay_sessions_active/relay_sessions_created_total/relay_session_close_total/relay_leg_bytes_total/relay_pair_rejected_total/relay_breaker_open/aerofold_relay_offers_total/aerofold_relay_quota_rejections_total）→**CLI 形态（R2-A5/B-R2-9 钉死；R3-A5/A6 终态）**：`bash tools/m7/m7-snapshot.sh before|after`——before 存本地 tmp 快照（**不落盘不产 stdout 件**）；after 输出 delta 一行 JSON（**schema=8 项指标逐指标 delta 对象，如 {"relay_sessions_created_total":+1,"relay_leg_bytes_total":N,…}——V3 逐指标断言的提取源，禁标量 delta**）；T2 调用落盘 `… | tee <label>.metrics.json`（仅 after 单件）；**tmp 基线缺失时 after 输出同形 error JSON（R3-F3：空跑=T2 漏跑 before 均落此形态）**；抓取失败输出 `{"delta":0,"error":"…"}` 同形；脚本内禁嵌 token/key）。3. 新建 tools/m7/m7-judge.sh（判分器；**输入文件清单（R1-P3-5+R2-A3 命名契约统一；R3-A2 补第四形态）**=raw/ 下：单进程轮 `<label>.out`、pair 轮 `<label>.host.out`+`<label>.guest.out`、经中继轮加 `<label>.conns.log`（采集动作=T2 每轮后，见 T2 步骤头）+观测快照 `<label>.metrics.json`（delta 断言 created_total/leg_bytes/breaker_open 逐指标提取源）→逐轮 `ROUND <label> | exit=<h/g> | promoted= fallback= bytes= | close_code=` 一行判定；缺件=标 MISSING 留痕；判据表内嵌=**T2 各轮判据逐字参数化（R1-B5）**，含 selftest 轮判据（R1-B7）；**单进程轮模板取值（R3-PM2）**：exit 取唯一进程 exit、promoted/fallback/close_code 留空；**matrix-总表.md 表头（R3-PM3）**=`| ROUND | exit(h/g) | promoted | fallback | bytes | close_code | 备注 |` 七列定义随脚本头部注释给出）。4. SRS §8.3 适用性表复核（§2 表 7 实质行+兜底行+排除理由——写入 docs/plans 本文件者勿动，复核结果差异记 §8）。5. 矩阵轮次表设计稿（执行网×轮次×判据——落 .caliber/exec/2026-09-25-u-m2-07-acceptance-matrix/matrix-design.md，含每轮命令逐字草稿+限流节拍排程+**四项判据口径同步进草稿：-api 旗标警示（P1-1）/GUEST_TICKET 五行第 4 行与 role=host/rate_hint=0（P3-9/P3-10）/m2probe 主路径唯一（P2-2）——R2-B-R2-4 补齐后两项**；T2 判据以步骤内联为准（草稿冲突时）。

验证期望：`ls server/wsprobe-linux server/wsprobe.exe tools/m7/m7-snapshot.sh tools/m7/m7-judge.sh .caliber/exec/2026-09-25-u-m2-07-acceptance-matrix/matrix-design.md` 全在场（R1-B13：双构建都断言）；本地 `go vet ./cmd/wsprobe/` 零告警；`bash -n tools/m7/*.sh` 语法零错；m7-snapshot.sh 空跑输出合法 JSON（delta=0 或 error 形态）；`git check-ignore server/wsprobe-linux server/wsprobe.exe` 双命中。

### T1 — ECS 部署门

画像: 性质=操作; 难度=集成; 领域词=[ECS 部署链, healthz 门, override 锁步, 最终二进制纪律]
技能消费: verification-before-completion

步骤：1. 锁步检查：`ssh ecs-prod 'cat /opt/aerofold/server/compose.override.yaml'` 记录在案（动 ports/环境则同步 override——本单元预期零 compose 变更）。2. 部署**以下列内联命令为准（U-M2-01 T4 同语义流式变体；先例=docs/plans/2026-09-23-u-m2-01-ws-relay-smoke-plan.md T4 节——R1-P3-8 补路径，禁「逐字照先例」两权威）**：前置侦察（compose ps+`ls .env Caddyfile compose.yaml` 在位核对——R2-A8 内联展开「三件套」）→备份（`ssh ecs-prod 'mkdir -p /opt/aerofold/backup-m7 && cp -a /opt/aerofold/server/compose.yaml /opt/aerofold/server/Caddyfile /opt/aerofold/backup-m7/'`——R1-P1-2 目标目录显式+**R2-A1/B6：ssh 非交互 cwd=home，源必须绝对路径（先例同款）；验证断言补两文件在场**）→`git archive HEAD server/ | gzip | ssh ecs-prod 'tar xzf - -C /opt/aerofold'`（原地合并禁 mv——陷阱①）→`scp server/wsprobe-linux ecs-prod:/tmp/` + `ssh ecs-prod 'mkdir -p /opt/aerofold/bin && mv /tmp/wsprobe-linux /opt/aerofold/bin/ && chmod +x /opt/aerofold/bin/wsprobe-linux'`（R1-P3-7：bin 目录不存在需建）→核对小流工具：`ssh ecs-prod 'test -x /tmp/m2probe-linux && echo PRESENT || echo MISSING'`（缺则 `cd tools/m2probe && GOOS=linux GOARCH=amd64 go build -o m2probe-linux ./cmd/m2probe`——R3-A9：独立 go module 非 server/ cwd+scp 至 ecs-prod:/tmp/m2probe-linux，R2-A9/B-R2-8 与核对路径同一；fresh-F1 同源本机构建见 T0 步骤 1 m2probe.exe）→`ssh ecs-prod 'cd /opt/aerofold/server && docker compose --profile m2relay up -d --build m2relay server'`（R1-B9 ssh 内执行+R2-A10 与先例同形补 --profile；**本单元不重建 caddy（R2-B-R2-7：up 只含 m2relay+server 两服务，force-recreate 死条款删除）**）→healthz 门（ssh 内 curl -sk https://203-0-113-10.sslip.io/m2relay/healthz 含 "status":"ok"+/api/v1/health=404 维持）。3. **最终二进制纪律宣告**：本次部署后至矩阵跑完禁再 up --build（logs 清空陷阱）。4. ECS 上 wsprobe 版本自检：`/opt/aerofold/bin/wsprobe-linux -h 2>&1 | grep -c scenario` ≥1（-scenario 旗标在场）。

验证期望：healthz 门双断言实录；`ssh ecs-prod 'ls -la /opt/aerofold/bin/wsprobe-linux'` 在场+scenario 旗标 grep ≥1；compose ps 六容器 Up；**备份两文件在场：`ssh ecs-prod 'ls /opt/aerofold/backup-m7/compose.yaml /opt/aerofold/backup-m7/Caddyfile'` 双命中（R3-A1/F1：mkdir 成功即过=假备份，cp 失败必须在此暴露）**；部署命令全文逐字落盘 matrix-design.md 部署节。

### T2 — 矩阵执行（三执行网）

画像: 性质=操作; 难度=判断; 领域词=[hairpin 轮, loopback 轮, 公网中继轮, 观测 delta, 判分]
技能消费: [systematic-debugging（红轮分诊）, verification-before-completion]

**编排者抽查停点（litmus-C6 上移块头）：T0 commit 后、T2 开始前，对 matrix-design.md 抽查三项（端点/旗标/认证形态）——先读本块再动手**。步骤（每轮命令逐字照 matrix-design.md；**判据以本步骤内联为准（R2-B-R2-4：T2 无 T1 同款声明会与草稿冲突无裁判）**；raw 落盘 .caliber/exec/<本单元>/raw/——**命名契约统一（R2-A3/B-R2-3）**：单进程轮 `<label>.{out,err}`、quicprobe pair 轮 `<label>.{host,guest}.{out,err}`、指标快照 `<label>.metrics.json`、conn 日志摘录 `<label>.conns.log`（**经中继轮=hairpin R1/R2+公网 R1/R2 共 4 轮；loopback 4 轮为 quicprobe 内存 relay 不经 ECS m2relay、不采集（R3-A8 枚举钉死）**——每轮后采集：`ssh ecs-prod 'cd /opt/aerofold/server && docker compose logs --since 10m m2relay' 2>&1 | grep "path=/m2relay/" | grep -F "$SID8" > $REPO/.caliber/exec/2026-09-25-u-m2-07-acceptance-matrix/raw/<label>.conns.log`（**$SID8=五行第 2 行 `SID=` 值前 8 位过滤（非第 1 行 SESSION_ID——litmus-C5 加固）——R3-A7：10m 窗宽混入上轮行，按 sid 收窄；$REPO=仓库根，全部落盘路径仓库根相对（R3-F2 cwd 统一）**；R2-A2/B-R2-2 采集动作源；m7-judge 缺件=该轮标 MISSING 留痕不判分）；m7-judge 逐轮判定落 **matrix-总表.md（工作件=.caliber/exec/<本单元>/matrix-总表.md，R2-B-R2-10 钉死；T5 平移入 u07-matrix.md 五段③）**）：
1. **hairpin 轮**（ECS ssh 内自环 2 轮 R1/R2；**同一 ssh 会话内完成 eval+全部 ssh 内判据（fresh-F3：变量不跨 ssh 调用存活），五行 NAME=value 回存本地 raw/<label>.out 供 SID8/TOKEN_A 提取与 %.8s 脱敏转录**）：`eval "$(/opt/aerofold/bin/wsprobe-linux -scenario rendezvous -api https://203-0-113-10.sslip.io -insecure-tls …)"` 造会话（轮间 sleep 61）。**快照时序（R3-PM1 钉死）：m7-snapshot before 于造会话之前（本地跑）→轮内业务→after 于小流后——delta 语义=本轮增量，before 放链尾=基线含整轮 delta≈0 假红**。**旗标警示（R1-P1-1 实证）**：rendezvous 模式忽略 -url、实际用 -api（默认 http://127.0.0.1:8080 会静默走 localhost 明文绕开 Caddy TLS=假绿）——**禁用 -url，必须 -api**。→GET relay-offer（`curl -H "Authorization: Bearer $TOKEN_A"`）200 载荷 role=host 含 `"rate_hint":0`（默认关恒 0，禁写「含字段」不可证伪断言）；GUEST_TICKET 断言=rendezvous 五行第 4 行非空（其由 rendezvous 内部以 token② 兜底拉取，TOKEN_A curl 只得 host 视角）→GET relay-usage 四字段（只读）→diag checks quick+快照 nat_type 在场（请求体参数照 docs/api/contract-v1.md §3.9——litmus-C4 勘正节号）→**中继数据面小流（主路径唯一，R1-P2-2 删「或」）**：hairpin 轮=`/tmp/m2probe-linux`（T1 核对在场，ssh 内全路径执行——R2-B-R2-8 裸名不在 PATH）；**公网轮=本机 `tools/m2probe/m2probe.exe` 直连 sslip（fresh-F1 裁定①：数据面真走公网——搬进 ssh=公网数据面空洞假绿，与 wsprobe 同款警示）**小窗流（**窗口参数=phase-0 小窗组 `-windows 2 -max-mib 1` 量级，锚=docs/plans/2026-09-23-u-m2-01-ws-relay-smoke-plan.md §T5 统一参数钉死段——litmus-C2 替换假锚：u02 evidence grep m2probe/-windows 零命中，真先例在 u01 plan §T5**）→m7-snapshot before/after delta（relay_sessions_created_total ≥+1/relay_leg_bytes_total >0/close reason 合法）+独立断言：wsprobe 单设备模式 `-url <sslip> -seed <hex> -device <id> -post-path relay -measured-mbps N -session $SESSION_ID -token $TOKEN_A -listen :0` 上报链 200——**C1 实证：-post-path 仅单设备模式生效且 -url/-seed/-device 必填（rendezvous 五行不含 seed/device，须当场 register 一次性设备铸造，属 GC 白名单合法业务流；三元组铸造+单设备 wsprobe 形态先例=.caliber/exec/2026-09-23-u-m1-05-tus-diag-plan/ 附近 u04-chain.sh（编排者抽查门核对项）；-listen 短窗即退；litmus-C1 替换 fresh-F4 假锚：u01 plan §T5 全为 m2probe 吞吐轮零处 -post-path）**；AC16 链路可见性服务端面。
2. **loopback 轮**（本机 4 轮，构成=决策 10 同一口径）：quicprobe selftest 1 轮（判据 R1-B7：exit 0+末行 JSON 在场）+pair A1_r1 正常档 2 轮（promoted=true 双端 exit 0+bytes 互核恰等）+FI_k1 故障档 1 轮（guest fallback=true+exit 0）——判据照 t5-matrix 判分纪律（.caliber/exec/2026-09-25-u-m2-05-quic-punch/t5-matrix.md）。
3. **ECS-公网中继轮**（本机 wsprobe.exe→ECS 2 轮，轮间 sleep 61——限流按 IP 计本机连发必 429，R1-B3）：本机 `wsprobe.exe -scenario rendezvous -api https://203-0-113-10.sslip.io -insecure-tls` 五行直出（同禁 -url 警示）→同 hairpin 判据集+本机侧 raw 留存（本机出网到 ECS=真公网中继路径；U-M2-06 relay-offer 429 语义只读验证 unlimited:true 形态）。本机 wsprobe/quicprobe 跑判据合法（R1-B4）；**执行面拆分（R2-A7）：wsprobe.exe 必须本机跑（搬进 ssh=真公网路径消失假绿变体）；relay-offer/relay-usage/diag 等 curl 判据仍 ssh 内执行**。**TOKEN_A 跨界通道（R3-A4）**：本机 eval 后经双引号 ssh 传展开（`ssh ecs-prod "curl -H 'Authorization: Bearer $TOKEN_A' …"`——双引号使本地 shell 先展开再传输）；命令实录落盘时 TOKEN_A/票值一律 %.8s 脱敏（G4/G6）。
4. 红轮分诊纪律：单轮红→期望值复核→环境/判据/实现三类归因**留痕=matrix 总表备注列（R1-B8 落点钉死）**；同形 FAIL×3→停+升级。**断连纪律（R1-P3-11）**：ssh 断连轮标 INTERRUPTED 留 raw 残件+断连时点，重跑保持 sleep 61 节拍。（编排者抽查门已上移至本块头——litmus-C6 单点化。）

验证期望：三网轮次全执行（hairpin 2+loopback 4+公网 2=8 有效轮）**raw 按四形态清单断言（R3-A10）：经中继 4 轮各 .out/.err/.metrics.json/.conns.log 四件齐；loopback 4 轮各 .out/.err（pair 轮 .host/.guest 双份）**；m7-judge 总表 ≥8 行（含红轮存档行）；**观测 delta 断言（T2 执行期裁定勘误，见 §8）**：hairpin/公网轮 metrics.json 照采（诚实记录）但 created/leg_bytes/breaker_open 逐指标断言 SUSPENDED-U-M2-08（attach 元素缺位——judge 判据表标 SUSPENDED 注记不判 FAIL）；替代断言=loopback 4 轮 VERDICT=PASS+hairpin 控制面三 curl 断言 PASS+公网 echo exit 0+窗口行在；限流节拍零违规（轮间 sleep 61 在命令实录中在场）。

### T3 — D20 裁决落地（ADR）

画像: 性质=文档; 难度=判断; 领域词=[ADR, D20, 决策记录, 挂起勾销]
技能消费: 无

步骤：1. 取号钉死 **ADR-0009**（R1-P2-3：SRS §4 已预登记 ADR-0002–0008 给决策一~七——「以 ls 为准」会产出撞号的 ADR-0003；0009 避让预登记块，ADR 头部注一行避让理由）。2. 写 docs/adr/ADR-0009-d20-relay-probe-duration.md（头部注「编号避让 SRS §4 预登记块 0002-0008」）：裁决=维持 5s（AEROFOLD_RELAY_ACCEPT_PROBE_SECONDS 默认 5 零 diff）；依据=U-M2-01 J3 无衰减实证（a-cel 5.54=5.54、最紧 hairpin 3.99≥3.49——60s/30s×0.8 判据全网全 run PASS）+FR-10.2 语境+测量程序可复现（U-M1-07 plan v3.1 钉）；被否方案=30s（无衰减实证下延长探针纯增用户等待）；重审条件=生产实证中继限速判定偏差≥20% 或 QoS 形态变化（b-home CGNAT policer 扩散）。3. 挂起表勾销：.campaign/program/aerofold-m2.yaml U-M2-06 块若引用 D20 挂起——实际挂起行在 evidence u06 §6 挂起表（盘上件）+plan u06 §0 挂起表——勾销动作=T4 收口盘点统一处理（本任务只产 ADR+u07 evidence 内登记）。4. relay-limits.md「D20 占位」节补一行 ADR-0009 指针（含 "ADR-0009" 字面——T3 验证锚）。

验证期望：`ls docs/adr/ADR-0009-d20-relay-probe-duration.md` 在场；ADR 含依据数字（5.54/3.49/0.8 判据）+重审条件+避让注；`grep -c "ADR-0009" docs/architecture/relay-limits.md` ≥1（R1-P3-3：现状已有 5 行含 D20，grep D20 零区分度——锚必须用新引入 token）；零代码 diff（`git diff main -- server/ cmd/` 仅 T0 的 wsprobe 构建产物不入 git——server/ 源码零改动断言）。

### T4 — 挂起项收口盘点+M2 收口报告

画像: 性质=文档; 难度=判断; 领域词=[收口盘点, 移交表, known-issues, 里程碑报告]
技能消费: 无

步骤：1. 七项挂起逐项终裁（brief 收口清单+§0 预裁——D20/KI-018 收口、SG 升格里程碑级残余、KI-019/WS 盲区移交 U-M2-08、shaper 维持裁定+数据佐证、u02/u03/u05 其余行逐项）落 u07 evidence「挂起移交表」（收口/移交/升格三态+触发器+去向）。2. M2 收口报告节（evidence u07 内）：里程碑结论（六单元交付一段话汇总+矩阵执行结果汇总+残余风险）+M3 输入（对 U-M2-08 的接口清单：客户端上报发送侧/闸面重评/KI-019 对称冻结）。3. docs/known-issues.md 与 docs/TODO.md 的 M2 相关 open 项盘点更新（**同域登记纪律**（出处=docs-map §9 会话收尾四层路由——R1-B12 删 T0⑤ 悬空指称）：本单元产生的 open 项=SG 放行催办/KI-018 复验结论若有更新——逐条核对后编辑，无则明说「盘点零命中」）。4. SG 升格：用户侧催办事项在收口报告中显著位置（连续四单元+真 NAT 补证被阻塞的里程碑级影响）。

验证期望：挂起移交表 7 行全落盘（三态各带触发器）；收口报告节在场；`grep -c "M2 收口\|里程碑" .campaign/evidence/m2/u07-acceptance-matrix.md` ≥2；known-issues/TODO 的编辑 diff 或「零命中」声明留痕。

### T5 — 证据六节+gate 提请

画像: 性质=文档; 难度=集成; 领域词=[证据六节, G6 扫描, 回归断言, CI 取证]
技能消费: [verification-before-completion, code-review（备选双轴走查）]

步骤：1. 写 .campaign/evidence/m2/u07-acceptance-matrix.md 六节（照 u05 判例；**五段式映射（R1-B11）**：u07-matrix.md 五段整体作为 §2 的附录件锚——§2 验证矩阵实录=8 轮总表+部署门实录+「详见 u07-matrix.md 五段」指针，判据逐字=五段②、场景覆盖与挂起=五段④均在附录件内）：§1 交付面与方法（含工具面链 wsprobe/quicprobe/m7-*/t5 模板平移声明）/§2 验证矩阵实录/§3 V1-V6 核销表/§4 G4+G6 脱敏核验（G6 三重扫描实录：真值/32-hex/devtok 字面全 0 命中）/§5 差异与待办（挂起移交表 7 行+SG 里程碑级残余+执行期偏差登记）/§6 结论（提请 gate+M2 收口声明+M3 输入指针+**gate 锚行=evidence 末行与 program yaml U-M2-07 块 gate 路径逐字一致——由编排者 gate 时机械比对（R1-B15）**）。2. 回归断言终验：`git diff main -- server/internal/relay/ crates/ tools/quicprobe` =空+`go test -race -count=1 ./...`（cwd=server/）全绿+`go vet ./...` 零告警+`gofmt -l .` 空。3. CI 取证（编排者执行：push 分支+workflow_dispatch+回填 run id——T5 执行者留 <<CI-RUN-ID>> 占位）。4. **组装 u07-matrix.md（R3-A3：生产动作钉死）**——将 matrix-总表.md 平移入五段③轮次总表+档位小结，并按决策 4 五段定义组装全件（①=方法与自检声明抄 T2 步骤头纪律、②=T2 各轮内联判据逐字、④=场景覆盖与挂起表（引用 evidence §5 挂起移交表）、⑤=实录注记+全轮附录**分轮型转录（litmus-C3 堵 G6 红线：经中继 4 轮五行含 TOKEN_A 真值末行，禁逐字入证据）**：quicprobe 4 轮=末行 JSON 附录（本身不含 sid，u05 先例）；经中继 4 轮=五行 %.8s 脱敏转录（真值仅 raw/ 留存，沿 t5-working-sids 工作稿不入证据先例））。5. u07-matrix.md 与 raw/ 就位核验。

验证期望：六节全在场+V1-V6 核销表；G6 扫描三模式 0 命中实录；回归断言四连全过；`test -f .campaign/evidence/m2/u07-acceptance-matrix.md`；CI 行占位与回填纪律声明。

## §5 验收判据 V1-V6

| # | 判据 | 锚 |
|---|---|---|
| V1 | 工具面：wsprobe 双构建在场+ECS 版本含 -scenario+tools/m7 双脚本语法/空跑合法+matrix-design.md 轮次表逐字命令 | T0 |
| V2 | 部署门：healthz 双断言+六容器 Up+wsprobe-linux ECS 在场+最终二进制纪律宣告+override 锁步检查留痕 | T1 |
| V3 | 矩阵执行：8 有效轮全执行 raw 按四形态留存+判分总表（≥8 行含红轮存档行）+**观测 delta 断言修正（T2 执行期裁定 B 修正版）**：loopback 4 轮 PASS+hairpin 控制面全判据（relay-offer/relay-usage/diag）+公网数据面可达性（m2probe echo 过公网 TLS）——created/leg_bytes/close_code/AC16 四断言 **SUSPENDED-U-M2-08**（/pair 双腿 attach 元素缺位：m2probe=测速端点不经 hub、wsprobe 不拨数据面，plan 期未实测 Caddyfile 路由与工具面 attach 能力）+限流节拍零违规 | T2 |
| V4 | D20 裁决：**ADR-0009** 在场+依据数字+重审条件+relay-limits.md 指针+零代码 diff 断言 | T3 |
| V5 | 收口盘点：挂起移交表 7 行三态+触发器+收口报告节+known-issues/TODO 盘点留痕 | T4 |
| V6 | 证据与回归：六节+V 核销+G6 三重扫描 0 命中+回归四连（relay/crates diff 空+test 全绿+vet 零告警+gofmt 净）+CI 行回填 | T5 |

## §6 风险登记

| # | 风险 | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|---|
| R1 | ECS 生产库被写脏 | 误在 ECS 执行 relay-usage POST | 生产账本污染 | 可逆（行级 DELETE） | 零写纪律钉死（§Global）+快照器只读；误写→立即编排者升级 |
| R2 | 矩阵假绿（降级被粉饰） | 降级路径未如实登记 | 收口报告失真 | 可逆 | 证据纪律（实录落盘+挂起表三态强制）+终审复核 |
| R3 | wsprobe 限流打爆 | 轮间 <60s | 会话铸造系统性失败 | 可逆（等待窗口重置） | matrix-design 排程内置 sleep 61+节拍在命令实录可查（R1-B3） |
| R4 | 部署清空 conn 日志 | 矩阵中途 up --build | 判据真值丢失 | 不可逆（日志没了） | 最终二进制纪律（T1 宣告+T2 禁重建） |
| R5 | 本地 curl Schannel 误用为判据 | 习惯性本地 curl | 假绿 | 可逆 | 本地 curl 禁判据（wsprobe/quicprobe 本机跑合法）；learnings 先例钉死（R1-B4 口径） |
| R6 | quinn/Rust 面误触 | 本单元预期零 Rust 改动 | 数据面回归 | 可逆 | diff 空断言+构建用 toolchain 直调先例 |
| R7 | 生产 device 表测试行累积 | 每轮 rendezvous 注册 | 微（dev 数据行） | 可逆（不清理） | u03 先例判「无需动作」+本单元登记累计量（R1-P2-1） |

## 技能消费裁定（编排者预绑，litmus 后复核）

T0/T1/T5=verification-before-completion（收尾逐条实证+部署门+证据六节）；T2=systematic-debugging（红轮分诊）+verification-before-completion；T3/T4=无专项（文档判断面）。全任务不绑 writing-plans/resolving-merge-conflicts（编排者职责面）。

## 审查总结（工序 3/3.5/4 完成）

R1 合裁 ~24 项（A 17+B 17 去重）→R2 合裁 ~14 项→R3 合裁 12 项→fresh 闸口 4 项→litmus 7 项，累计 ~61 项发现全落修（审计总线 10 行=.caliber/review-logs/2026-09-25-u-m2-07-acceptance-matrix-plan.md）。版本链：v1（46a84ba）→v2 R1（077a1f9）→v3 R2（e41283f）→v4 R3+收敛（68ecaeb）→v5 fresh 闸口 PASS（e1977ac+572606a）→v6 litmus READY。**流程级回写候选：fresh 闸口补锚必附锚目标 grep 实证（本次三锚断全标 fresh-F4）**。

## §8 执行期勘误（预留）

（收尾期勘误回写落点。同域登记表检查 plan 期裁定：known-issues/TODO 的 M2 域 open 项=T4 步骤 3 显式盘点对象；TODO「Idempotency-Key 三端点统补」与本单元无交集（零写端点）。**T2 执行期勘误（hairpin-r1 红轮双根因，裁定=B 修正版）**：①R1-P1-1 假绿警示前提证伪——数据面 URL 由服务端 relay_urls 下发（AEROFOLD_PUBLIC_ORIGIN→AssembleURLs），-api 仅驱动控制面；hairpin 轮 -api 改 http://127.0.0.1:8080（ECS 内网控制面，Caddy 部署态无 /api/* 公网路由=U-M1-06 既定顺延），-api 钉扎语义修正为「控制面入口钉扎」；②created_total/leg_bytes/pair conn 判据唯一来源=/pair 双腿 attach（hub host-first），现成工具面无 attach 元素（m2probe=source/sink/echo 测速端点不经 hub；wsprobe 铸票不拨数据面）→四断言 SUSPENDED-U-M2-08；③公网轮重定义=本机 m2probe.exe echo 直连 sslip（真公网数据面可达性证据），wsprobe 控制面判据不过公网边界；④AC16 -post-path 挂起同源；⑤E4 临时开窗裁定（M2RELAY_E4_PATHS=true→hairpin-r3+public 三轮→sed 删行复位，两向 recreate+healthz 会话内执行无独立落盘实录、终态复位经终审只读抽查证实；conn 判据已全 SUSPENDED 故重建清日志零判据损失；U-M2-01 矩阵同款标定形态）；⑥diag checks 请求体 peer_device_id 必填（TODO 契约缺口行）；⑦diag nat_type 投影自环卡驻（KI-020，二次复现落盘）；⑧m2probe 判据补 phase_final=complete（r2 upgrade_fail 漏判修正）；⑨public 轮 metrics/conns 豁免不采（不经 hub pair 面，R3-A10 断言适用性随裁定 B 失效）。**R1 阶段偏差登记**：①挂起收口第 7 项范围=brief 写「U-M2-02/03」而 plan 扩为「U-M2-02/03/05 其余挂起行」（扩域裁定——u05 挂起行也需收口盘点，R1-B16）；②loopback 4 轮构成定稿=selftest 1+A1_r1 2+FI_k1 1（与 **plan v1 决策 10 初稿**「各 2 轮」的偏差=吸收 selftest 轮，R1-B2/R2-A6 指向修正）。）
