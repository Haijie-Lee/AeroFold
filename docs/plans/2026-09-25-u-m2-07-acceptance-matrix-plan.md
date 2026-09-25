# U-M2-07 Plan — 三网验收矩阵与 M2 收口

> 单元：aerofold-m2 / U-M2-07（program 文件=.campaign/program/aerofold-m2.yaml U-M2-07 块；gate 锚=.campaign/evidence/m2/u07-acceptance-matrix.md 与该文件 gate 行逐字一致）。
> goal-drift 对照基准=.caliber/exec/2026-09-25-u-m2-07-acceptance-matrix/stage1-alignment.md（阶段 1 对齐快照：对照表 14 行+挂起裁定输入 7 项+决策点 10 项+前提 10 条全实证）。
> 引擎路由=coding-forge；预分配表免产。
> 单元分支=2026-09-25-u-m2-07-acceptance-matrix（基线=6624a90=U-M2-06 merge 后的 main）；全部产物在单元分支提交。

## §0 对齐快照

### 目标重推

M2 六单元（WS 中继数据面/rendezvous/契约/nat classify/QUIC punch fast-path/限速双闸）已各自 gate，本单元做**里程碑级收口**：在可执行网络环境上跑端到端验收矩阵（工具面已齐：wsprobe rendezvous 一键造会话五行 eval/quicprobe pair 末行 JSON/观测双 /metrics 面），把挂起项收口盘点（D20 裁决落地=唯一预期"配置裁决"产物；KI-018 复验；SG/KI-019/WS 盲区显式移交 U-M2-08），产出 M2 收口报告。一句话：**把六个绿灯拧成一个里程碑收口，红的地方如实点名**。

### 道层条款

- 价值排序：①生产面零污染（ECS 生产库禁写——配额面只读复验+CI 引用；数据面零回归不改 hub/shaper/CREDIT）②证据诚实（skip/降级/不可达逐条登记，禁假绿；实录落盘不摘要转述）③可复现（每轮命令逐字落盘+raw 留存，第三方可重跑）④收口裁决可追溯（D20 裁决产物=ADR 编号件）⑤工具资产化（矩阵执行器/快照器落 tools/ 长期复用）。
- 不可妥协项：G4/G6 脱敏（sid/票值 %.8s；M2RELAY_TICKET_KEY/M2RELAY_TOKEN 真值与 32-hex 形态禁入 git/文档/证据/命令行回传——ECS .env 经 ssh 终端读取手动拷入）；本地 curl Schannel 必断**禁作判据**（判据一律 ECS 侧 ssh 内执行）；wsprobe rendezvous 重跑间隔 >60s（IP 维限流 20 次/60s，被拒也计数）；`docker compose up --build` 清空容器 logs→最终二进制部署后**一次性跑完全矩阵**（判据依赖 conn 日志）；ECS compose.override.yaml `!override` 静默吞 ports 变更→动 compose 前锁步检查；数据面零回归（`git diff main -- server/internal/relay/` 空+crates/ 空）。
- 失败的形状：最恶劣=矩阵红被粉饰成绿（证据假绿）/生产库被写脏；其次=判据不可复现（命令未落盘）；再次=D20 裁决无 ADR 凭证（下单元无法引用）。

### 开放决策点+裁定记录（编排者裁定，10 项）

1. **三网口径**：执行网集合={hairpin（ECS 自环经公网 sslip 完整 TLS 路径）/loopback-双地址（本机 127.x 双址）/ECS-公网中继（本机→ECS sslip）}；引用网集合={a-corp/a-cel/b-home=U-M2-01 标定档案（J1-J5+吞吐表），不重跑}。程序名「三网」=三执行网；引用网提供环境维度。真 NAT punch 补证=SG 放行后挂起项。
2. **执行顺序**：T0 工具面（编译+脚本）→T1 ECS 部署门→T2 矩阵执行（hairpin→loopback→公网中继，逐网 raw 落盘）→T3 D20 裁决→T4 收口盘点+报告→T5 证据+gate。
3. **wsprobe 复用**：rendezvous 场景为造会话发动机（五行 eval 直出 SESSION_ID/SID/HOST_TICKET/GUEST_TICKET/TOKEN_A）；ECS 旧版缺 -scenario→T0 重编译部署。
4. **证据形态**：t5-matrix.md 五段式平移（u07-matrix.md=①方法与自检②判据逐字③轮次总表+档位小结④场景覆盖与挂起表⑤实录注记+全轮 JSON 附录；raw/ 同目录留存）。
5. **D20 裁决产物**：docs/adr/ 新 ADR（编号顺延既有 ADR-0002..0008→查实后取号）；裁决=维持 5s 探针（依据=U-M2-01 J3 无衰减实证 a-cel 5.54=5.54/最紧 hairpin 3.99≥3.49+U-M2-06 挂起表触发器）；AEROFOLD_RELAY_ACCEPT_PROBE_SECONDS 默认 5 零配置 diff。
6. **M2 收口报告落点**：.campaign/evidence/m2/u07-acceptance-matrix.md 收口节（里程碑结论+挂起移交表+M3 输入）+docs/known-issues.md 与 docs/TODO.md 的 M2 相关 open 项盘点更新（T0⑤ 同域登记纪律）。
7. **矩阵失败判据**：同形 FAIL×3→停+升级（t5 纪律）；单轮红→分诊（期望值复核→环境问题修环境/判据问题修判据留痕/实现问题=本单元预期零实现改动，若证实实现 bug 则升级编排者裁定是否扩单元范围）。
8. **SRS §8.3 裁剪**：适用性表入 plan §2（逐条：适用→纳入矩阵判据/不适用→排除+理由一行）；M2 中继面视角下 36 条中预计适用 ≤10 条。
9. **配额面验证方式**：写路径禁触 ECS 生产库——CI run 36131852884 integration 真库证据引用+ECS 只读 GET relay-usage 复验（读不写）。
10. **quicprobe 角色**：loopback 轮代表档复验（U-M2-05 14 轮中的 A1_r1 正常档+FI_k1 故障档各 2 轮=4 轮），非全 14 轮重跑（状态机本体已证）。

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
2. ECS wsprobe=09-23 旧版缺 `-scenario`（源码 main.go:66 已含 rendezvous）→T0 重编译。
3. 本地 quicprobe debug+release 双份在场（tools/quicprobe/target/）；本地 wsprobe 无 exe（go 1.27.1 可编译，GOCACHE 纪律）。
4. SG 3478/3479/udp 公网双超时（实时复证）→公网 STUN classify 补证继续挂起。
5. 本地 curl 对 sslip 域 http_code=000（Schannel 必断）→**全部判据命令在 ECS ssh 内执行**。
6. wsprobe 限流：IP 维 20 次/60s（被拒也计数）→轮间 >60s。
7. ECS compose.override.yaml git 外件 `!override` 静默吞 ports→T1 部署前锁步检查步骤。
8. m2relay 指标=m2relay 私有 registry :9094（容器 loopback 发布）；server 指标=:8080/metrics（同 API 口）——抓取先例=手工 curl+目测，本单元 T0 落快照器脚本。
9. token 链：wsprobe rendezvous 自含铸造（TOKEN_A 五行直出）；E4 token 真值在 ECS server/.env（ssh 终端读取手动拷入，禁落盘）。
10. 数据面零回归锚：`git diff main -- server/internal/relay/ crates/ tools/quicprobe` =空（本单元唯一预期 Go diff=cmd/wsprobe 无改动+tools/m7/ 新增脚本+docs/）。

## Global Constraints

- 本 plan 唯一权威；与 stage1-alignment.md 冲突以本文件为准（偏差记 §8）。
- **生产面零污染**：ECS PG 只读（本单元零 INSERT/UPDATE/DELETE 经 8080 写路径——relay-usage POST 禁在生产 ECS 执行）；矩阵写路径只触 m2relay 数据面（合法业务流）与本机 loopback。
- G4/G6：sid/票值 %.8s；M2RELAY_TICKET_KEY/M2RELAY_TOKEN 真值+32-hex 形态禁入 git/文档/证据/回传命令行（G6 三重扫描收尾执行）。
- 数据面零回归：`git diff main -- server/internal/relay/ crates/ tools/quicprobe` =空；workspace 测试零红。
- 判据真实性：判据命令一律 ECS ssh 内或本机本地跑（本地 curl Schannel 禁判据）；实录当场落盘（禁摘要转述——U-M2-04 R-证据实录纪律）。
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
| 其余 29 条 | 排除 | 客户端/收端/UI/IPv6 域（M3/M5 里程碑）——本单元为中继面收口 |

## §3 运行上下文

- Go 命令 cwd=server/ 且 `export GOCACHE=F:/workspaces/AeroFold/.gotmp/.gocache`；Rust 面 quicprobe 用既有 target/ 产物（若需重编译：直调 C:/Users/Administrator/.rustup/toolchains/stable-x86_64-pc-windows-msvc/bin/cargo.exe——火绒 shim 绕行先例）。
- ECS：`ssh ecs-prod`；部署面 /opt/aerofold/server；公网 https://203-0-113-10.sslip.io（Caddy TLS）；判据命令全部 ssh 内执行。
- 限流节拍：wsprobe rendezvous 轮间 >60s——矩阵轮次排程含 sleep 61（执行器内置）。
- CI：integration 真库为配额面证据源（run 36131852884 已绿引用）；本单元分支收尾照常 workflow_dispatch 取证（回归面）。

## §4 任务块

### T0 — 工具面准备+矩阵设计件

画像: 性质=配置; 难度=集成; 领域词=[wsprobe 重编译, 矩阵执行器, 指标快照器, 适用性裁剪]
技能消费: verification-before-completion

步骤：1. 本地构建 wsprobe（linux/amd64 交叉：`GOOS=linux GOARCH=amd64 go build -o wsprobe-linux ./cmd/wsprobe`，cwd=server/）+本地 windows exe（`go build -o wsprobe.exe ./cmd/wsprobe`）。2. 新建 tools/m7/m7-snapshot.sh（指标快照器：curl 两 /metrics 面（m2relay :9094 经 ssh 隧道或 ECS 本地 curl；server :8080/metrics 同理）→grep 指标名清单（relay_sessions_active/relay_sessions_created_total/relay_session_close_total/relay_leg_bytes_total/relay_pair_rejected_total/relay_breaker_open/aerofold_relay_offers_total/aerofold_relay_quota_rejections_total）→before/after delta 输出一行 JSON；脚本内禁嵌 token/key）。3. 新建 tools/m7/m7-judge.sh（判分器：消费 wsprobe stdout 五行+closed code 行+quicprobe 末行 JSON→逐轮 `ROUND <label> | exit=<h/g> | promoted= fallback= bytes= | close_code=` 一行判定；判据表内嵌——参数化 PASS/FAIL 预期形态照 §0 决策 7）。4. SRS §8.3 适用性表复核（§2 表 7 行+排除理由——写入 docs/plans 本文件者勿动，复核结果差异记 §8）。5. 矩阵轮次表设计稿（执行网×轮次×判据——落 .caliber/exec/<本单元>/matrix-design.md，含每轮命令逐字草稿+限流节拍排程）。

验证期望：`ls server/wsprobe-linux tools/m7/m7-snapshot.sh tools/m7/m7-judge.sh .caliber/exec/2026-09-25-u-m2-07-acceptance-matrix/matrix-design.md` 全在场；本地 `go vet ./cmd/wsprobe/` 零告警；`bash -n tools/m7/*.sh` 语法零错；m7-snapshot.sh 对本地空跑（无 ECS）输出合法 JSON（delta=0 形态）。

### T1 — ECS 部署门

画像: 性质=操作; 难度=集成; 领域词=[ECS 部署链, healthz 门, override 锁步, 最终二进制纪律]
技能消费: verification-before-completion

步骤：1. 锁步检查：`ssh ecs-prod 'cat /opt/aerofold/server/compose.override.yaml'` 记录在案（动 ports/环境则同步 override——本单元预期零 compose 变更）。2. 部署照 U-M2-01 T4 先例逐字：前置侦察（compose ps+三件套）→备份（mkdir -p /opt/aerofold/backup-m7 && cp -a compose.yaml Caddyfile）→`git archive HEAD server/ | gzip | ssh ecs-prod 'tar xzf - -C /opt/aerofold'`（原地合并禁 mv——陷阱①）→scp wsprobe-linux→ECS chmod+x 置 /opt/aerofold/bin/→`docker compose up -d --build m2relay server`（零配置变更时**跳过** force-recreate caddy——仅镜像更新）→healthz 门（ssh 内 curl -sk https://203-0-113-10.sslip.io/m2relay/healthz 含 "status":"ok"+/api/v1/health=404 维持）。3. **最终二进制纪律宣告**：本次部署后至矩阵跑完禁再 up --build（logs 清空陷阱）。4. ECS 上 wsprobe 版本自检：`/opt/aerofold/bin/wsprobe-linux -h 2>&1 | grep -c scenario` ≥1（-scenario 旗标在场）。

验证期望：healthz 门双断言实录；`ssh ecs-prod 'ls -la /opt/aerofold/bin/wsprobe-linux'` 在场+scenario 旗标 grep ≥1；compose ps 六容器 Up；备份目录在场；部署命令全文逐字落盘 matrix-design.md 部署节。

### T2 — 矩阵执行（三执行网）

画像: 性质=操作; 难度=判断; 领域词=[hairpin 轮, loopback 轮, 公网中继轮, 观测 delta, 判分]
技能消费: [systematic-debugging（红轮分诊）, verification-before-completion]

步骤（每轮命令逐字照 matrix-design.md；全部 raw 落盘 .caliber/exec/<本单元>/raw/<label>.{out,err}；m7-judge 逐轮判定落 matrix 总表）：
1. **hairpin 轮**（ECS ssh 内自环 2 轮 R1/R2）：`eval "$(wsprobe-linux -scenario rendezvous -url https://203-0-113-10.sslip.io -insecure-tls …)"` 造会话（轮间 sleep 61）→GET relay-offer（TOKEN_A+GUEST_TICKET）200 载荷含 rate_hint 字段→GET relay-usage 四字段（只读）→diag checks quick+快照 nat_type 在场→m2probe/中继数据面小流（或 wsprobe -post-path relay 上报链）→m7-snapshot before/after delta（relay_sessions_created_total ≥+1/relay_leg_bytes_total >0/close reason 合法）。
2. **loopback 轮**（本机 4 轮）：quicprobe selftest 1 轮+pair A1_r1 正常档 2 轮+FI_k1 故障档 1 轮（判据照 t5-matrix 判分纪律：正常档 promoted=true 双端 exit 0+bytes 互核恰等；故障档 guest fallback=true+exit 0）。
3. **ECS-公网中继轮**（本机 wsprobe.exe→ECS 2 轮）：本机跑 rendezvous（-url sslip）五行直出→同 hairpin 判据集+本机侧 raw 留存（注意：本机出网到 ECS=真公网中继路径——U-M2-06 双闸的 relay-offer 429 语义在本轮只读验证 unlimited:true 形态）。
4. 红轮分诊纪律：单轮红→期望值复核→环境/判据/实现三类归因留痕；同形 FAIL×3→停+升级。

验证期望：三网轮次全执行（hairpin 2+loopback 4+公网 2=8 轮）raw 在场；m7-judge 总表 8 行全落盘；观测 delta 断言（created_total 增量≥3/leg_bytes>0/breaker_open=0）逐项实录；限流节拍零违规（轮间 sleep 61 在命令实录中在场）。

### T3 — D20 裁决落地（ADR）

画像: 性质=文档; 难度=判断; 领域词=[ADR, D20, 决策记录, 挂起勾销]
技能消费: 无

步骤：1. 查 docs/adr/ 现有编号取下一号（ADR-0002..0008 预登记先例——实存编号以 ls 为准）。2. 写 docs/adr/<号>-d20-relay-probe-duration.md：裁决=维持 5s（AEROFOLD_RELAY_ACCEPT_PROBE_SECONDS 默认 5 零 diff）；依据=U-M2-01 J3 无衰减实证（a-cel 5.54=5.54、最紧 hairpin 3.99≥3.49——60s/30s×0.8 判据全网全 run PASS）+FR-10.2 语境+测量程序可复现（U-M1-07 plan v3.1 钉）；被否方案=30s（无衰减实证下延长探针纯增用户等待）；重审条件=生产实证中继限速判定偏差≥20% 或 QoS 形态变化（b-home CGNAT policer 扩散）。3. 挂起表勾销：.campaign/program/aerofold-m2.yaml U-M2-06 块若引用 D20 挂起——实际挂起行在 evidence u06 §6 挂起表（盘上件）+plan u06 §0 挂起表——勾销动作=T4 收口盘点统一处理（本任务只产 ADR+u07 evidence 内登记）。4. relay-limits.md「D20 占位」节补一行 ADR 指针。

验证期望：`ls docs/adr/` 新 ADR 在场且编号顺延；ADR 含依据数字（5.54/3.49/0.8 判据）与重审条件；`grep -c "D20" docs/architecture/relay-limits.md` ≥2（占位节+ADR 指针）；零代码 diff（`git diff main -- server/ cmd/` 仅 T0 的 wsprobe 构建产物不入 git——server/ 源码零改动断言）。

### T4 — 挂起项收口盘点+M2 收口报告

画像: 性质=文档; 难度=判断; 领域词=[收口盘点, 移交表, known-issues, 里程碑报告]
技能消费: 无

步骤：1. 七项挂起逐项终裁（brief 收口清单+§0 预裁——D20/KI-018 收口、SG 升格里程碑级残余、KI-019/WS 盲区移交 U-M2-08、shaper 维持裁定+数据佐证、u02/u03/u05 其余行逐项）落 u07 evidence「挂起移交表」（收口/移交/升格三态+触发器+去向）。2. M2 收口报告节（evidence u07 内）：里程碑结论（六单元交付一段话汇总+矩阵执行结果汇总+残余风险）+M3 输入（对 U-M2-08 的接口清单：客户端上报发送侧/闸面重评/KI-019 对称冻结）。3. docs/known-issues.md 与 docs/TODO.md 的 M2 相关 open 项盘点更新（T0⑤ 同域登记：本单元产生的 open 项=SG 放行催办/KI-018 复验结论若有更新——逐条核对后编辑，无则明说「盘点零命中」）。4. SG 升格：用户侧催办事项在收口报告中显著位置（连续四单元+真 NAT 补证被阻塞的里程碑级影响）。

验证期望：挂起移交表 7 行全落盘（三态各带触发器）；收口报告节在场；`grep -c "M2 收口\|里程碑" .campaign/evidence/m2/u07-acceptance-matrix.md` ≥2；known-issues/TODO 的编辑 diff 或「零命中」声明留痕。

### T5 — 证据六节+gate 提请

画像: 性质=文档; 难度=集成; 领域词=[证据六节, G6 扫描, 回归断言, CI 取证]
技能消费: [verification-before-completion, code-review（备选双轴走查）]

步骤：1. 写 .campaign/evidence/m2/u07-acceptance-matrix.md 六节（照 u05 判例+t5-matrix 五段式内嵌：§1 交付面与方法（含工具面链 wsprobe/quicprobe/m7-*/t5 模板平移声明）/§2 验证矩阵实录（8 轮总表+逐轮 JSON 附录+部署门实录）/§3 V1-V6 核销表/§4 G4+G6 脱敏核验（G6 三重扫描实录：真值/32-hex/devtok 字面全 0 命中）/§5 差异与待办（挂起移交表 7 行+SG 里程碑级残余+执行期偏差登记）/§6 结论（提请 gate+M2 收口声明+M3 输入指针））。2. 回归断言终验：`git diff main -- server/internal/relay/ crates/ tools/quicprobe` =空+`go test -race -count=1 ./...`（cwd=server/）全绿+`go vet ./...` 零告警+`gofmt -l .` 空。3. CI 取证（编排者执行：push 分支+workflow_dispatch+回填 run id——T5 执行者留 <<CI-RUN-ID>> 占位）。4. u07-matrix.md 与 raw/ 就位核验。

验证期望：六节全在场+V1-V6 核销表；G6 扫描三模式 0 命中实录；回归断言四连全过；`test -f .campaign/evidence/m2/u07-acceptance-matrix.md`；CI 行占位与回填纪律声明。

## §5 验收判据 V1-V6

| # | 判据 | 锚 |
|---|---|---|
| V1 | 工具面：wsprobe 双构建在场+ECS 版本含 -scenario+tools/m7 双脚本语法/空跑合法+matrix-design.md 轮次表逐字命令 | T0 |
| V2 | 部署门：healthz 双断言+六容器 Up+wsprobe-linux ECS 在场+最终二进制纪律宣告+override 锁步检查留痕 | T1 |
| V3 | 矩阵执行：8 轮全执行 raw 全留存+判分总表 8 行+观测 delta 断言（created ≥+3/leg_bytes>0/breaker_open=0）+限流节拍零违规 | T2 |
| V4 | D20 裁决：ADR 编号顺延在场+依据数字+重审条件+relay-limits.md 指针+零代码 diff 断言 | T3 |
| V5 | 收口盘点：挂起移交表 7 行三态+触发器+收口报告节+known-issues/TODO 盘点留痕 | T4 |
| V6 | 证据与回归：六节+V 核销+G6 三重扫描 0 命中+回归四连（relay/crates diff 空+test 全绿+vet 零告警+gofmt 净）+CI 行回填 | T5 |

## §6 风险登记

| # | 风险 | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|---|
| R1 | ECS 生产库被写脏 | 误在 ECS 执行 relay-usage POST | 生产账本污染 | 可逆（行级 DELETE） | 零写纪律钉死（§Global）+快照器只读；误写→立即编排者升级 |
| R2 | 矩阵假绿（降级被粉饰） | 降级路径未如实登记 | 收口报告失真 | 可逆 | 证据纪律（实录落盘+挂起表三态强制）+终审复核 |
| R3 | wsprobe 限流打爆 | 轮间 <60s | 会话铸造系统性失败 | 可逆（等待窗口重置） | 执行器内置 sleep 61+节拍在命令实录可查 |
| R4 | 部署清空 conn 日志 | 矩阵中途 up --build | 判据真值丢失 | 不可逆（日志没了） | 最终二进制纪律（T1 宣告+T2 禁重建） |
| R5 | 本地 curl Schannel 误用为判据 | 习惯性本地 curl | 假绿 | 可逆 | 判据一律 ssh 内；learnings 先例钉死 |
| R6 | quinn/Rust 面误触 | 本单元预期零 Rust 改动 | 数据面回归 | 可逆 | diff 空断言+构建用 toolchain 直调先例 |

## 技能消费裁定（编排者预绑，litmus 后复核）

T0/T1/T5=verification-before-completion（收尾逐条实证+部署门+证据六节）；T2=systematic-debugging（红轮分诊）+verification-before-completion；T3/T4=无专项（文档判断面）。全任务不绑 writing-plans/resolving-merge-conflicts（编排者职责面）。

## §8 执行期勘误（预留）

（收尾期勘误回写落点。同域登记表检查 plan 期裁定：known-issues/TODO 的 M2 域 open 项=T4 步骤 3 显式盘点对象（非 T0⑤ 拖延）；TODO「Idempotency-Key 三端点统补」与本单元无交集（零写端点）。）
