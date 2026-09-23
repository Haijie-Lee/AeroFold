# U-M2-01 Plan — E4 gate：最小 WS 中继三网数据面冒烟与吞吐标定（D20 了结输入）

- 单元：U-M2-01（campaign: aerofold-m2；brief = .campaign/program/U-M2-01-brief.md）
- 日期：2026-09-23；级别：L；引擎：coding-forge（代码主导 + git）；**v6（工序 4 彩排 75 点 triage 后：编号速查框 + cwd 钉死 + idle 40s + LEAKS 边界 + RAW 命名 + 技能消费回写）**
- 分支：`2026-09-23-u-m2-01-ws-relay-smoke`（自 main 切出；C7 隔离默认 branch 模式）
- plan 文本：本文档；审计：`.caliber/review-logs/2026-09-23-u-m2-01-ws-relay-smoke-plan.md`（R0 自审 2 + R1 双声部 30 行）

## §0 对齐快照（源 = 用户裁定链 + plan-reviewer 咨询 m2-preplan-review.md，非本次新澄清）

### 0.1 目标重推

回答一个 gate 问题：**自研 Go WS bulk 中继的 HTTPS 形态流，会不会像 iroh 中继流一样被
境内三网过滤（KI-018 同型）？** 顺带产出：三网吞吐曲线（R22 要求的 5/15/30/60s 四窗）、
ECS 管道容量实测值（替换「67 Mbps 配置值」假象）、D20 了结所需的全部数据。
不过 = 架构回炉（上报用户重裁定）；过 = U-M2-02 中继生产化的前提成立。

### 0.2 道层条款

- 价值排序：数据面可达性裁决 > 吞吐标定 > 限速配置数据 > 曲线完整性。
- 不可妥协项：判据测前钉死（§5），禁止测后拟合（U-M1-07 plan Review Focus 5 纪律）；
  服务端侧证据与客户端感知三角定位（learnings/2026-09-23-domestic-tls 判别链 step 6）；
  阴性结果（gate FAIL）也是合法交付，不是 plan 失败（U-M1-07 先例）。
- 失败的形状：任何一网 midstream_cut 且服务端日志显示「连接到达且中途死」（判定式见 §5
  J1）= KI-018 同型命中；upgrade 都过不去 = 先查部署面再判过滤。

### 0.3 开放决策点 + 方案选定记录

| 决策点 | 选定 | 依据 |
|---|---|---|
| 中继代码放哪 | `server/cmd/m2relay`（生产 Go monorepo 内） | U-M2-02 将在此演化生产中继；compose 构建上下文自然；CI 覆盖 |
| 探针客户端放哪 | `tools/m2probe`（独立 module，二进制 m2probe） | **与既有 `server/cmd/wsprobe`（U-M1-03/04 控制面鉴权实录工具，依赖 internal 包故在 server module）显式区分**：本工具 = 数据面吞吐探针（零 server 依赖）；R2-14 更名避撞车 |
| WS 库 | `github.com/coder/websocket`（server/go.mod 既有 v1.8.15，零新增依赖；**R1-T1 按推荐修**，用户可否决回退 gorilla——隔离小） | 同模块单一 WS 栈；避免双 WS 库并存 |
| 端点形态 | sink / source / echo 三 WS 端点 + healthz，无配对 | E4 = 客户端↔中继直测（relay 即对端），无需双端配对；配对属 U-M2-02 |
| 帧大小 | 256 KiB（262144 B）二进制帧 | 咨询意见：大帧更像 HTTPS 搬运，避免 DERP 式小包指纹 |
| 挂载方式 | compose 服务 `m2relay`（profile `m2relay`）+ Caddy `/m2relay*` 路由 | iroh-relay 先例（profile 隔离）；复用 Caddy LE 证书（KI-017 不新增签发面） |
| 防滥用 | query 参数 token（部署时生成，恒时比较） | 咨询「防滥用设计级必须」的 spike 最小版；生产化归 U-M2-02 |
| 双对称打洞/端口预测 | 不在本单元（矩阵真终稿已定） | process-log [27] |
| E2（UDP/443 打洞变体）/ E5（IPv6） | 不在本单元，候选挂 U-M2-03 brief | DAG 裁定时已排除出 01 |

### 0.4 挂起项（带触发器）

| 挂起 | 触发器 |
|---|---|
| 中继限速配置取舍（8MiB/s 继承与否） | U-M2-06，以本单元 T5 实测管道容量为输入 |
| E1b（锥型志愿者对打洞采样） | 用户接入主流电信/联通家宽时 |
| D20 正式了结（5s vs 30s 验收探针） | 本单元 T5 数据产出后，U-M2-06 出清报告 |
| KI-017（sslip.io 域名迁移） | 真实公网客户端接入前（生产客户端 U-M2-02 起即真实面） |

### 0.5 前提清单

1. ECS 主实例 203.0.113.10 在跑 server-stack（compose + caddy，ACME_DOMAIN=203-0-113-10.sslip.io，LE 证书在卷）——relay-operations.md 实况。
2. SG 80/443/TCP 已放行（7842/UDP 与本单元无关）——relay-operations.md §安全组。
3. 本机 Go 1.27.1 windows/amd64（实测）；纯 Go 无 cgo，可交叉编译 linux/amd64。`ssh ecs-prod` 别名已在 `~/.ssh/config` 配置（密钥已装）。**本机无 docker（实测）**、**本机 grep=ugrep 7.8.4 对 GBK 流需 `grep -a`**（R1-F3/F4 实测）。
4. 三网可用性：A-企业宽带（本机默认）、A-联通蜂窝（用户可切，出口 203.0.113.30 段）、B-家宽（Win11 + m2probe zip，用户跑）。
5. Clash 在本机为系统代理形态、TUN 关闭（TUN 曾自启污染采样，KI-018a）——T5 步 0 预检硬性复核（Go/http 默认不走系统代理，直连路径即被测路径）。
6. server-ci 对 server/** 变更触发（push 仅 main，分支期 CI 不拦——T1 本地验证须自带 gofmt 断言，R1-F19）。

## §0.6 编号速查（零背景执行者必读；溯源详情在文末审计文件，执行不需要读）

- **审查溯源编号**（R0/R1/R2/R3-F*/B*/B3-*/B-R2-*/PM-*）：本文经过三轮双声部对抗审查 + 闸口 + 彩排，这些是审查发现 ID，标注在每处修复旁作「为什么这样定」的举证。**执行无需读取**；定义见 `.caliber/review-logs/2026-09-23-u-m2-01-ws-relay-smoke-plan.md`。
- **campaign/SRS 编号**：E4=本单元 gate 实验名；E1b/E2/E5=暂缓实验（不在本单元）；Q3=U-M1-07 测量程序裁定（逐窗独立建连、防热身污染）；FR-8.17=SRS 保活双阈值（15s 探测/30s 判死）；FR-10.4=SRS 保底速率 5 Mbps；FR-10.2=SRS 探针时长参数；R22=SRS「中继四窗吞吐曲线」风险项；K21=campaign 单元五行输出包格式（T6 已就地展开）；D1-D4=程序纪律四条（G1-G4 已就地展开）；C7=分支隔离惯例；KI-018=iroh 中继三网被过滤终态（本 gate 的动机）；KI-018a=TUN 自启污染采样的先例；KI-017=sslip.io 域名风险。
- **learnings 引用**：正文各处已就地复述其可执行内容，learnings 文件仅作溯源。
- **仓库既有件**：server/Caddyfile、server/compose.yaml、server/Dockerfile、server-ci.yml 为仓库实文——执行时照实文操作，本 plan 只写增量。

## §1 Global Constraints

- G1 状态只认落盘文件（D1）。
- G2 程序层只编排（D2）——本 plan 是单元内执行 plan，不受此限。
- G3 门：证据齐才迁移（D3）——collect/gate 证据 = .campaign/evidence/m2/u01-ws-relay-smoke.md。
- G4 不稀释：不折叠 caliber 停止点（D4）。
- G5 判据测前钉死：§5 判据表任何数值不得在看到数据后修改；若判据本身写错，按「断言 FAIL 分诊协议」（§6 R7）处置并留痕。
- G6 密钥面：M2RELAY_TOKEN 值（32 hex 字符）只允许出现在 ECS `server/.env`、探针命令行（含 B 端 README 内的命令行——该 zip 不入 git）、执行终端回显；禁止进入任何 git 文件、docs、evidence、ledger（T6 LEAKS 机械断言）。
- G7 成本上界：ECS 出站流量预算硬顶 **24 GB（十进制，计费同口径，≈19 元）**；缺省参数（每 run `-max-mib 2000`）满打 dl 8 runs（4 网 × 2）≈ 16.8 GB（十进制，8×2000MiB=16000MiB，R3-7）。任何参数改动（含 J5 预算升级）与**任何重跑（R3-10）**先按实际已耗重算十进制总量，超硬顶 → 该动作不执行、改走 INCONCLUSIVE 归档，并记 ledger Ruling。【R2-7 User Challenge：初版 4GB → 轮 1 16GB → 本版 24GB 的演进须用户确认；G7 单位统一十进制 GB，R2-5/B-R2-2 消歧义】

## §2 Review Focus（审查者重点，≤5）

1. 逐窗独立建连的真实性（Q3 纪律）——V6 用服务端日志按 path 分组计数交叉核对。
2. capped 窗语义（预算尽立即关连 + 剩余窗跳过不建连 + summary `skipped` 计数 + capped 窗 `phase="complete"`，§3.2 R2-3）——T3 例 2 验证。
3. token 泄漏面为零（G6）——T6 LEAKS 机械断言（真值注入 + 32-hex 形态 + devtok）。
4. Caddyfile 变更不破坏既有断言（server-ci.yml :49 `/api/v1/health` 经 Caddy 404）——T4 步 7 验证。
5. 用户网络切换的真实性（蜂窝切换后出口 IP 必须实测变化）——T5 步 0 断言。

## §3 契约矩阵（跨任务唯一真源）

### 3.1 HTTP/WS 端点（m2relay 监听 :8084，容器内）

| 端点 | 方法/协议 | 请求 | 成功响应 | 失败 |
|---|---|---|---|---|
| `/m2relay/healthz` | GET | - | 200 `{"status":"ok","version":"e4","uptime_s":<int>}`（普通 HTTP，**不产生 conn 日志行**） | - |
| `/m2relay/source` | WS 升级 GET | query: `token` | 升级后**满速持续推送** 262144 B 二进制帧（无节流；总量由客户端关连时点封顶——预算耗尽即关/窗末即关）直至对端关闭 | 401（token 错）/400 |
| `/m2relay/sink` | WS 升级 GET | query: `token` | 升级后持续接收二进制帧、计数、丢弃 | 401/400 |
| `/m2relay/echo` | WS 升级 GET | query: `token` | 升级后对每帧原样回发 | 401/400 |

**连接并发契约（R1-F2，字面实现必守）**：
- 每个 WS 连接 = **独立读泵 + 写泵两个 goroutine**。控制帧（ping/pong/close）仅在 Read 侧被库处理——纯写循环不读 = 对端 ping 永远得不到 pong = 30s 误杀。读泵负责：收数据帧计数/回发、自动应答对端 ping（coder/websocket 在 Read 中自动回 pong）、保活记账。
- 写侧发 ping 一律走库的 control 写接口（`conn.Ping(ctx)`），禁止与数据帧共用裸 Write 并发。
- **双向对称保活**：两端各每 15s 发一枚 ping（FR-8.17 探测周期）；**死判据基准 = 距最近一次收到任何帧（数据/ping/pong）≥30s** → 主动关闭。服务端关闭日志 `reason="keepalive_timeout"`；客户端关闭前置 `phase="midstream_cut"`。
- token 校验：恒时比较（`crypto/subtle`）query `token` vs env `M2RELAY_TOKEN`；不匹配 → HTTP 401（升级前）。

**服务端日志（stdout，docker logs -t 采集；仅 WS 连接产生）**：
```
[m2relay] conn path=/m2relay/<sink|source|echo> remote=<ip:port> opened
[m2relay] conn path=<同上> remote=<ip:port> closed bytes_in=<n> bytes_out=<n> dur_s=<f> reason="<s>"
```
- `remote` 取 **X-Forwarded-For 首值**（Caddy reverse_proxy 默认追加；各网真公网 IP，供 V6 逐网归组，R2-6），无 XFF 时回落 TCP peer（本机冒烟态）。
- `reason` 枚举：`peer_close`（对端正常关闭/EOF）/ `keepalive_timeout` / `error:<细节>`。

**env**：`M2RELAY_TOKEN`（必填非空，缺失/空 → 启动即退出 exit 2）；`M2RELAY_ADDR`（缺省 `:8084`）。

### 3.2 m2probe CLI（tools/m2probe，独立 module）

```
m2probe -url wss://203-0-113-10.sslip.io/m2relay -mode dl|ul|echo|idle \
        -windows <秒,逗号分隔> -max-mib <n> -label <标签> \
        [-resolve 203.0.113.10] -token <K>
```

| flag | 语义 |
|---|---|
| `-url` | WS 基址（dl→`/source`，ul→`/sink`，echo→`/echo`，idle→`/echo` 自动拼接） |
| `-mode` | dl=收（测 ECS 出站）；ul=发（测入站）；echo=往返（健全性）；**idle=零数据挂机保活验证（发 0 字节，仅保活帧）** |
| `-windows` | 逗号分隔窗秒，逐窗**独立建连**（Q3）；无缺省，缺省 = 用法错 exit 2 |
| `-max-mib` | ul/echo = 客户端发送字节预算；dl = 客户端接收字节预算；**idle 模式忽略此 flag（允许缺省）**。预算耗尽 → **当前窗立即关闭连接（不等名义窗末，R2-3），剩余窗全部跳过不建连**，汇总行记 `skipped:<n>`；窗行数 = 实际执行的窗数（≤ 窗数） |
| `-label` | 标签，逐行透传（客户端不自测网络身份） |
| `-resolve` | 可选；钉 IP 直拨（TLS SNI 仍用 url 域名）——sslip.io 默认解析器超时的既有环境问题。**命令模板中的方括号 = 可选标记，粘贴时去掉方括号本体（R2-13）** |
| `-token` | M2RELAY_TOKEN 值 |

- **mbps = bytes × 8 ÷ window_sec ÷ 1e6**（10^6 bit/s，同 U-M1-07 plan:73；**保留 2 位小数、四舍五入**，R2-15）。**window_sec 恒为名义窗长**——capped 窗提前关连时该值是协议一致量而非真实吞吐（口径钉死，勿「修正」）。
- **预算取整（彩排 2.12）**：全部预算值（16/4/1/8/2000/4000 MiB）均为 262144 B 帧长的整数倍（4/16/1/32/8000/16000 帧），字节计数无 overshoot 歧义。
- **echo 口径（R1-F13）**：预算与行内 `bytes` 均只计**客户端发送侧**；回发仅作循环一致性存在，不计数。
- **预算耗尽语义（R2-3 重设计，替代 v2 的挂窗背压方案）**：capped 窗**立即关连**（发送侧已达预算即关），行 `capped:true` + 已传 bytes；**capped 窗 `phase="complete"`（预算主动关连属正常关闭，非死亡——B3-4，否则 exit 语义与例 2 矛盾）**；无「挂到窗末的半死态」→ 停读背压与保活死判的互斥不存在。
- 窗行（stdout，每窗一行 JSON，窗末输出）：
  `{"label":"<l>","mode":"<m>","window_sec":<n>,"bytes":<n>,"mbps":<f>,"capped":<bool>,"phase":"<p>","rtt_ms":<f|null>,"elapsed_ms":<n>}`
  - `phase` ∈ `complete`（持续到窗末正常收发/挂机）/ `upgrade_fail`（WS 升级未成）/ `midstream_cut`（升级后、窗末前连接死亡，含 30s 保活死）
  - `bytes`：dl = 客户端实际接收；ul/echo = 客户端实际发送；idle 恒 0；预算顶格场景该值为**精确断言值**（R1-B8）
  - `rtt_ms` = 窗内 pong RTT 最小值；无样本 = null
- 末行汇总恰 1 行：`{"role":"summary","label":"<l>","mode":"<m>","windows":[{"window_sec":<n>,"mbps":<f>,"phase":"<p>"}...],"skipped":<n>,"phase_final":"<p>"}`（R2-9：元素形状钉死；`phase_final` = 按 midstream_cut > upgrade_fail > complete 取最差）
- exit：0 = 全执行窗 phase=complete；1 = 任一窗 upgrade_fail/midstream_cut；2 = 用法错。
- **保活并发契约（R2-2，coder/websocket 库语义实测）**：`Ping(ctx)` 同步阻塞等 pong，且 pong 仅在 Read 循环内被消费——**禁止在读泵内联调用**。客户端结构 = 读泵 goroutine + 独立保活 goroutine（每 15s 发一枚 ping 计 RTT）+ 数据泵；保活死判（30s 未收到任何帧 → 关闭前置 `phase="midstream_cut"`）运行在读泵。idle 模式 = 无数据泵，仅读泵 + 保活 goroutine。

### 3.3 部署契约

| 件 | 内容 |
|---|---|
| `server/Dockerfile.m2relay` | golang:1.27-alpine 构建（GOPROXY build-arg 同主 Dockerfile）→ alpine:3.22 运行段；EXPOSE 8084；ENTRYPOINT m2relay |
| `server/compose.yaml` 追加服务 | `m2relay:` build(context `.`、dockerfile `Dockerfile.m2relay`、args `GOPROXY: ${GOPROXY_BUILD:-https://proxy.golang.org,direct}` 镜像 server 服务既有形态——`${GOPROXY_BUILD}` 为 compose 既有变量，ECS `server/.env` 已配 goproxy.cn（ecs-environment.md §网络环境真相）) + `profiles: ["m2relay"]` + `environment: M2RELAY_TOKEN: ${M2RELAY_TOKEN:-}`（空值时二进制 exit 2 = 设计行为；真值由 ECS `server/.env` 提供）+ depends_on caddy(service_started)；顶级 volumes 不新增 |
| `server/Caddyfile` 追加 | `handle /m2relay* { reverse_proxy m2relay:8084 }`（置于 fallback `respond 404` handle **之前**） |
| ECS `server/.env` 追加 | `M2RELAY_TOKEN=<openssl rand -hex 16 产物 = 32 hex 字符>`（R1-B2/F8：LEAKS 形态以此为准） |

## §4 任务块

### T1 m2relay 服务端（server/cmd/m2relay/main.go）

画像: 性质=新增; 难度=集成; 领域词=[go, websocket, server]

**cwd = `server/`（本任务全部命令）**。

步骤：
0. 预检：`go env GOPROXY`——若为 `https://proxy.golang.org,direct` 且直连不可达（`go mod download` 超时），设 `$env:GOPROXY="https://goproxy.cn,direct"`（或 Git Bash `export GOPROXY=...`）后重试（R1-F20）。本单元**不得引入新依赖**：coder/websocket 已在 server/go.mod（R1-T1）。
1. 实现 §3.1 全部契约（读泵/写泵分离 + 对称保活 + reason 枚举逐字）。
2. `gofmt -l .` → **空输出**；`go vet ./... && go build ./... && go test ./...` 全 PASS（既有测试不受影响）。
3. 本机冒烟（Git Bash 窗口 A）：`M2RELAY_TOKEN=devtok M2RELAY_ADDR=:18084 go run ./cmd/m2relay`。
4. 冒烟断言（Git Bash 窗口 B）：
   - `curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:18084/m2relay/healthz` → `200`
   - `curl -s http://127.0.0.1:18084/m2relay/healthz` → 含 `"status":"ok"` 与 `"version":"e4"`
   - `curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:18084/m2relay/source` → `401`
5. commit（`feat(m2relay):`，显式路径暂存 `git add server/cmd/m2relay server/go.mod server/go.sum`）。

技能消费: [verification-before-completion（步 2/4 断言实证）, code-review（commit 前 diff 对照 §3.1 契约）, systematic-debugging（断言 FAIL 先取证）]

Interfaces: Produces §3.1 全表（T3/T4 消费）。

### T2 接线三件套（Dockerfile.m2relay + compose 服务 + Caddyfile 路由）

画像: 性质=配置; 难度=集成; 领域词=[docker, compose, caddy]

**cwd = 仓库根 `F:\workspaces\AeroFold`（本任务 grep 断言的 `server/` 前缀按此解析）**。

1. 新建 `server/Dockerfile.m2relay`（§3.3 行 1；构建命令 `CGO_ENABLED=0 go build -trimpath -o /bin/m2relay ./cmd/m2relay`）。
2. `server/compose.yaml` 追加 m2relay 服务（§3.3 行 2；不含 ports 发布——仅 Caddy 内网反代可达）。
3. `server/Caddyfile` 追加 §3.3 行 3 路由块。
4. 本地验证（**本机无 docker，R1-F4**——`docker compose config` 挪 T4 ECS 侧）：`grep -c 'm2relay' server/compose.yaml` → ≥3；`grep -c 'Dockerfile.m2relay' server/compose.yaml` → `1`；`grep -c 'handle /m2relay' server/Caddyfile` → `1`；`grep -c 'respond 404' server/Caddyfile` → `1`（fallback 仍在，learnings 规则 H）。
5. commit（`feat(m2relay): compose+caddy wiring`，显式路径暂存）。

技能消费: [verification-before-completion（步 4 grep 断言）, code-review（对照既有 compose/Caddyfile 惯例）]

Interfaces: Consumes T1；Produces T4 部署面。

### T3 m2probe 客户端（tools/m2probe）

画像: 性质=新增; 难度=集成; 领域词=[go, websocket, windows, cross-compile, measurement]

**cwd = `tools/m2probe/`（除 T5 注明的 Run0 场景）**。

1. module init（go.mod 首行 `module m2probe`，本地模块名无远程路径） + 实现 §3.2 全契约（逐窗独立建连/名义窗长/预算尽立即关连跳过余窗/读泵+保活 goroutine 分离）。
2. 构建（先于自环，R2-10；若拉取依赖超时，按 T1 步 0 复核 GOPROXY）：`mkdir -p ../../.caliber/exec/2026-09-23-u-m2-01-ws-relay-smoke-plan`（cwd=tools/m2probe）→ `go build -o ../../.caliber/exec/2026-09-23-u-m2-01-ws-relay-smoke-plan/m2probe.exe ./cmd/m2probe` 与 `GOOS=linux GOARCH=amd64 go build -o ../../.caliber/exec/2026-09-23-u-m2-01-ws-relay-smoke-plan/m2probe-linux ./cmd/m2probe`。
3. 自环验证（cwd=tools/m2probe，服务端 = T1 的 `go run` :18084；**若 ：18084 已不响应，按 T1 步 3 重启后重验**；四例全字面可复制）：
   - 例 1：`../../.caliber/exec/2026-09-23-u-m2-01-ws-relay-smoke-plan/m2probe.exe -url ws://127.0.0.1:18084/m2relay -mode echo -windows 2 -max-mib 16 -token devtok -label t3-echo` → **恰 1 窗行** `bytes=16777216 mbps=67.11 capped=true`（顶格精确断言：16777216×8÷2÷1e6=67.108864→67.11）**+ 汇总行恰 1（skipped:0）** + exit 0。
   - 例 2：`...m2probe.exe -url ws://127.0.0.1:18084/m2relay -mode echo -windows 2,4 -max-mib 4 -token devtok -label t3-capped` → **恰 1 窗行** `bytes=4194304 mbps=16.78 capped=true`（预算尽即关连）**+ 汇总行 `skipped:1`** + exit 0。
   - 例 3：`...m2probe.exe -url ws://127.0.0.1:18084/m2relay -mode dl -windows 5 -max-mib 8 -token wrongtok -label t3-badauth` → **恰 1 窗行** `phase="upgrade_fail" bytes=0` + exit 1。
   - 例 4（保活机制本地实测——自环例 1-3 窗长 ≤5s 测不到 15s/30s 保活路径，R2-2 放大器封堵）：`...m2probe.exe -url ws://127.0.0.1:18084/m2relay -mode idle -windows 40 -token devtok -label t3-idle` → **恰 1 窗行** `phase="complete" bytes=0 rtt_ms≠null` + exit 0；服务端对应 /echo conn `dur_s`≈40、`reason="peer_close"`（**窗长 40s > 30s 死判阈值：存活跨过阈值即证明保活有效，规避 30s 边界竞态，彩排 2.11**。核对法：`docker logs -t` 过滤 `path=/m2relay/echo` 最后一条 conn closed 行——本机直连无 Caddy 无 XFF → remote 回落 TCP peer=127.0.0.1）。
4. commit（`feat(m2probe):`）。

技能消费: [verification-before-completion（步 3 四例精确断言）, code-review（diff 对照 §3.2 契约）, systematic-debugging（例不达期望先取证：环回速度 vs 实现 bug）]

Interfaces: Consumes §3.1；Produces §3.2（T5 消费）。

### T4 ECS 部署

画像: 性质=操作; 难度=集成; 领域词=[ecs, deploy, caddy, compose]

0. 前置侦察：`ssh ecs-prod 'cd /opt/aerofold/server && docker compose ps --format json | head -5 && ls .env Caddyfile compose.yaml'` → 记录在跑容器与三件套在位。
1. **备份（必须在覆盖之前，R1-B3）**：`ssh ecs-prod 'mkdir -p /opt/aerofold/backup-m2 && cp -a /opt/aerofold/server/compose.yaml /opt/aerofold/server/Caddyfile /opt/aerofold/backup-m2/'`。
2. 打包传输：`git archive HEAD server/ | gzip > /tmp/m2-server.tgz` → `scp /tmp/m2-server.tgz ecs-prod:/tmp/`。
3. 合并解压（**tar -C 原地合并，禁 mv 进非空目录，R1-F5/B4**）：`ssh ecs-prod 'tar xzf /tmp/m2-server.tgz -C /opt/aerofold'`（tarball 顶层即 `server/`，原地合并；.env 不在 archive 内不受影响）。核验：`ssh ecs-prod 'ls /opt/aerofold/server/cmd/m2relay/main.go /opt/aerofold/server/Dockerfile.m2relay /opt/aerofold/server/Caddyfile /opt/aerofold/server/compose.yaml'` → 四件全在。
4. token：`ssh ecs-prod 'grep -q M2RELAY_TOKEN /opt/aerofold/server/.env || echo "M2RELAY_TOKEN=$(openssl rand -hex 16)" >> /opt/aerofold/server/.env'`（值不回显到任何文档/台账，G6；执行者终端回显允许）。
5. ECS 侧校验 + 启动（R2-11：全部带 ssh + cd 包装；基础镜像经 ECS daemon registry-mirrors 拉取——ecs-environment.md §网络环境真相，PM-1 前置缓解，拉取失败按 R9 处置）：`ssh ecs-prod 'cd /opt/aerofold/server && docker compose --profile m2relay config >/dev/null && echo CFG_OK'` → `CFG_OK`；随后 `ssh ecs-prod 'cd /opt/aerofold/server && docker compose --profile m2relay up -d --build m2relay'`。
6. `ssh ecs-prod 'cd /opt/aerofold/server && docker compose up -d --force-recreate caddy'`（**零配置变更时 up -d 不会重建 + bind mount 旧 inode，R1-F6**）。
7. 验证（**全部在 ECS 上执行；本地 Win10 curl=Schannel TLS1.2 对该域必断，禁作判据，R1-F15**）：`ssh ecs-prod 'curl -s https://203-0-113-10.sslip.io/m2relay/healthz'` → 含 `"status":"ok"`；`ssh ecs-prod 'curl -s -o /dev/null -w '"'"'%{http_code}'"'"' https://203-0-113-10.sslip.io/api/v1/health'` → `404`（**既有安全语义：443 只暴露中继路径、API 不公网——server-ci.yml:49 同款断言，勿「修复」成 200**）。
8. **回滚路径（步 7 任一断言失败时逐字执行，R1-F21）**：`ssh ecs-prod 'cd /opt/aerofold/server && docker compose --profile m2relay stop m2relay && cp -a /opt/aerofold/backup-m2/compose.yaml /opt/aerofold/backup-m2/Caddyfile /opt/aerofold/server/ && docker compose up -d --force-recreate caddy'` → 复跑步 7 第二条断言应回 `404`（服务恢复态）→ 上报编排者归因。
9. 台账留痕：部署摘要一行写入 `.caliber/exec/2026-09-23-u-m2-01-ws-relay-smoke-plan/progress.md`（部署操作无 commit）。

技能消费: [verification-before-completion（步 5/7/8 全部以命令输出为证）, systematic-debugging（部署失败分层取证：config→up 日志→curl）]

Interfaces: Consumes T1/T2/T3 产物；Produces 已部署 m2relay 面（T5 消费）。

### T5 三网实验（本单元核心交付）

画像: 性质=操作; 难度=判断; 领域词=[experiment, measurement, nat, china-isp]

**label 命名表（R1-F17，逐字使用）**：`hairpin-dl1/dl2/ul1/ul2`、`a-corp-dl1/dl2/ul1/ul2`、`a-cel-dl1/dl2/ul1/ul2`、`b-home-dl1/dl2/ul1/ul2`；phase-0 专用：`<net>-p0-echo`、`<net>-p0-idle`（net ∈ hairpin/a-corp/a-cel/b-home）。**每 run 开跑时间戳记录入 evidence（B-R2-5 时间锚）**。

**统一参数钉死**：全部吞吐 runs `-windows 5,15,30,60 -max-mib 2000`；同网相邻 runs 间隔 ≥60s（跨网无此要求）。G7 核算：dl 8 runs（4 网 × 2）× 2000MiB ≈ 16.8 GB（十进制）≤ 24 GB ✓（ul 侧 ECS 入站免费）。

**token 送达（R1-B5）**：执行者 `ssh ecs-prod 'grep ^M2RELAY_TOKEN /opt/aerofold/server/.env'` 终端读取，手动拷入各命令行；B 端经 zip 内 README 的命令行形态传递（zip 不入 git，G6 自洽）。

**步 0 预检（每网开跑前必做；本机网在 A 机跑，B 端预检内嵌 README）**：
- 本机栈健康：`curl -s -o /dev/null -w '%{http_code}' https://www.baidu.com` → `200`（对照判据链步 1；本机 curl 对 sslip.io 域不可用同 R1-F15，baidu 域无碍）。
- TUN 检查：`netstat -rn | grep -a -c 198.18.` → `0`（**必须 `-a`：ugrep 对 GBK 输出 binary 判定吞计数，R1-F3 实测**；非 0 = TUN 开启 → 停，上用户处理）。
- 出口 IP 记录：`curl -s https://ifconfig.me`（失败 → 备源 `curl -s cip.cc` 复核，两源一致才放行，PM-5）→ 企业宽带 = 183.14.x 段；**Run2 断言：切蜂窝后必须为 203.0.113.30 段（段前缀匹配即过），不变 = 假切换，禁止开跑，等用户确认网络后重跑步 0**。
- sslip.io 解析：`nslookup 203-0-113-10.sslip.io` 失败/超时 → 本网全部命令追加 `-resolve 203.0.113.10`。

**phase-0（每网一次含 hairpin，dl runs 之前；R1-F10/B1 + B-R2-6 逐字定义；`[-resolve …]` 为可选标记——nslookup 失败时去括号附加该 flag，R2-13）**：
- P-echo：`m2probe -url wss://203-0-113-10.sslip.io/m2relay -mode echo -windows 2 -max-mib 1 -token <K> -label <net>-p0-echo [-resolve 203.0.113.10]` → exit 0 + 恰 1 窗行 `phase="complete"`；`bytes` 为信息字段——快网顶格 `bytes=1048576 mbps=4.19 capped=true`（1048576×8÷2÷1e6），慢网窗末 bytes<顶格属「路径慢」非过滤（**B-R2-7：慢≠FAIL**）。
- P-idle（空闲保活验证，窗长 40s>30s 死判阈值以跨过边界，彩排 2.11）：`m2probe -url wss://203-0-113-10.sslip.io/m2relay -mode idle -windows 40 -token <K> -label <net>-p0-idle [-resolve 203.0.113.10]` → 恰 1 窗行 `phase="complete" bytes=0` + exit 0；服务端对应 /echo conn `dur_s` ≈40、`reason="peer_close"`。**若 midstream_cut 且服务端 dur_s≈30±2s → 疑似边界竞态，重跑一次再判。**

**Run 0（hairpin 容量基线）**：①探针先上 ECS：`scp ../../.caliber/exec/2026-09-23-u-m2-01-ws-relay-smoke-plan/m2probe-linux ecs-prod:/tmp/`（cwd=tools/m2probe，R2-12）→ `ssh ecs-prod 'chmod +x /tmp/m2probe-linux'`（Windows→Linux 丢执行位）；②**ECS 上先跑 phase-0 两探**（label `hairpin-p0-echo`/`hairpin-p0-idle`，B-R2-6/R3-5——依赖①的产物，顺序不可倒）；③ECS 上 dl+ul 各 2 runs（token 取 `.env`，R2-11 同形 ssh 包装）——**hairpin 必须经公网 IP 走完整 Caddy/TLS 路径**：`-url wss://203-0-113-10.sslip.io/m2relay`。
**Run 1（A-企业宽带）**：本机 m2probe.exe，**先 phase-0 两探（label `a-corp-p0-echo`/`a-corp-p0-idle`，B3-8）**→ dl+ul 各 2 runs，label `a-corp-*`。
**Run 2（A-联通蜂窝）**：用户切网 → 步 0 预检（出口 IP 段断言硬门）→ **先 phase-0 两探（label `a-cel-p0-echo`/`a-cel-p0-idle`，B3-8）**→ dl+ul 各 2 runs → 用户切回。
**Run 3（B-家宽）**：B 端 zip（m2probe.exe + README-b.txt；pack 脚本自写 8 行 python：zipfile 两条 write——`m2probe.exe`→`m2probe.exe`、`README-b.txt`→`README-b.txt`，结构参考 `.caliber/exec/2026-09-23-u-m1-07-probe-calibration-plan/pack-b-udp-v2.py` 实文，R1-F18）→ README 内嵌：① B 端预检两行（baidu 200 + nslookup 分支）②**六条逐字命令**：phase-0 两探（`b-home-p0-echo`/`b-home-p0-idle`，R2-4）+ dl×2 + ul×2（label `b-home-*`，含 token 与 -resolve 分支说明）③ 输出回传方式：**只回传窗行与汇总行，禁止回传含 `-token` 的命令行（PM-3，token 经聊天/邮件外泄 = G6 事故）**；④ SmartScreen 提示（「更多信息→仍要运行」）+ zip 内附 SHA256 校验值（PM-4）。用户回传窗行/汇总行。

**实验收尾（T5 末尾固定动作）**：m2relay 容器**保留运行**（U-M2-02 复用，不拆除）；`docker compose ps` 快照入 RAW。B 端回传文本由编排者原样落 `raw/<b-home-label>.out`（4.11）。
**执行通则（全任务）**：每条验证命令执行后立即核对 exit code 与输出，与期望不符 → §6 分诊协议，不得先改实现（4.8）。

技能消费: [verification-before-completion（步 0 预检硬门）, systematic-debugging（phase-0 失败归因：慢≠过滤）]

Interfaces: Consumes T3 产物 + T4 部署面 + 用户三网配合；Produces RAW 数据（T6 消费）。

### T6 证据归档 + 门（R2-1：v2 丢失本块，v3 复原）

画像: 性质=文档; 难度=机械; 领域词=[evidence, documentation]

1. RAW 全量落 `.caliber/exec/2026-09-23-u-m2-01-ws-relay-smoke-plan/raw/`（**命名规范**：各 run stdout = `raw/<label>.out`；docker logs 快照 = `raw/docker-logs-<yyyymmdd-hhmm>.txt`，容器 ID 用 `ssh ecs-prod 'cd /opt/aerofold/server && docker compose ps -q m2relay'` 取（3D.2）；步 0 预检 = `raw/preflight-<net>.txt`；开跑时间戳表 = `raw/timestamps.md`）。
2. `gen-u01-evidence.py`（Write 工具落盘后执行——learnings 陷阱 3：>4KB 脚本禁 Bash heredoc；**接口**：入参 = `raw/` 目录，解析规则 = §3.2 窗行 JSON 逐行，输出 = evidence md）：读 RAW 组装 `.campaign/evidence/m2/u01-ws-relay-smoke.md`——三网×方向×窗表、J1-J5 逐条判定（引用 RAW 行）、服务端日志三角定位段（V6 计数 + V9 对账）、§0.4 挂起项刷新（D20 数据就位标注）。计数类断言由脚本从 RAW 现算，不写死数字（learnings 规则 C）。
3. **LEAKS 机械断言（脚本尾部，非零退出即失败）**：token 真值由环境变量 `M2RELAY_TOKEN_CHECK` 注入脚本（运行期 `os.environ` 读取，不落盘），对**产物全文**（= `.campaign/evidence/m2/` 全部文件 + `docs/plans/` 本 plan 文件；**不含 `.caliber/exec/`——G6 合法载体 README-b/zip 在彼处，扫描必误报，彩排 2.2**）做三重扫描：① 真值精确子串；② `[0-9a-f]{32}` 精确 32-hex 形态（带词边界，不误伤 40/64-hex 的 git SHA/容器 ID，R3-8）；③ `devtok` 字面量。任一命中 → print LEAKS + exit 1（G6）。
4. 五行输出包 `.campaign/program/U-M2-01-result.md`（K21 就地展开）：`verdict: pass|fail|concerns` / `结论: ≤3 行` / `证据: <文件指针清单>` / `实测: <预测 vs 实际，可空>` / `ruling: <新增 ruling 清单，可空>`。
5. `python "C:/Users/Administrator/.zcode/cli/plugins/cache/campaign-suite/campaign/0.5.0/tools/program.py" collect --program .campaign/program/aerofold-m2.yaml --unit U-M2-01 --elapsed <秒>` → 同路径 `gate` 子命令；`<秒>` = program.py start 时点至 gate 前的实际墙钟秒（取自台账时间戳）。
技能消费: [verification-before-completion（V8 LEAKS + gate 通过才可宣称完成）, systematic-debugging（LEAKS 命中先查命中源）]

6. 仓库侧 commit（plan 文档、tools/m2probe、server/** 若有未提交项；evidence 与 exec 目录均不在 git）。

## §5 判据（测前钉死，G5；R1-B10 提升为顶层）

| # | 判据 | 通过 | 失败处置 |
|---|---|---|---|
| J1 | KI-018 数据面裁决（逐网） | phase-0 两探全过（§4 T5 phase-0 判据）**且** 全部吞吐执行窗 `phase="complete"` **且** `capped:false` 吞吐窗与 P-idle conn 的服务端日志 `reason="peer_close"` 且 `dur_s ≥ 名义窗长×0.95`（**capped 窗与 P-echo 豁免 dur_s 条款——提前关连属预算语义非死亡，R3-1/B3-5**） | 任一窗 `midstream_cut`，或非豁免 conn `reason≠"peer_close"`，或非豁免 complete 窗 `dur_s<窗长×0.95` → **gate FAIL → 停止实验矩阵（不再跑后续网）→ 归档已有数据 → 上报用户**；`upgrade_fail` 单发 = 先查部署面再判过滤 |
| J2 | 单网可用性（FR-10.4，逐网 dl） | 60s 窗 mbps ≥ 5 | <5 → 归因记录（路径/限速）入 evidence，不静默 |
| J3 | D20 衰减（判据对 30s/60s，plan v3.1） | dl 60s 窗 mbps ≥ 30s 窗 mbps ×0.8（**逐 run 判，任一 run 违反即 J3 FAIL——「取较差」= 最差 run 决定结论**） | 衰减 ≥20% → FR-10.2 改 30s+斜率 REVISION 候选 |
| J4 | 管道容量归属（逐网 dl） | 60s 窗 mbps ≥ hairpin 60s 窗 mbps ×0.9 → 容量=ECS 管道；< ×0.5 → 单网路径瓶颈；介于 → 归因记录 | 数据入档，限速决策挂 U-M2-06（§0.4） |
| J5 | 判据窗 capped 排除（R1-F1 残余防线）+ 升级协议（R2-5/B-R2-3） | 判据用窗（30s/60s）`capped:false` 才入 J2-J4 | 判据窗 `capped:true` **或因 skipped 而缺席（预算死于更短窗，R3-9）** = 预算不足 → 该 run 预算翻倍（2000→4000MiB）重跑，**至多 1 次/run**；升级前必重算 G7 十进制余量（硬顶 24GB），不足 → 不重跑、该判据 INCONCLUSIVE 如实归档；**重跑仍触顶/缺席 → 同样 INCONCLUSIVE 归档 + ledger（B3-6/PM-2）**；每次升级 ledger Ruling |

5s/15s 窗照测照记不入判据（v3.1 Q3 burst 伪影裁定）。ul 全程记录不判。

## §6 验证总清单（阶段 5 断言源）

- V1 `grep -c 'handle /m2relay' server/Caddyfile` → `1`
- V2 `grep -c 'respond 404' server/Caddyfile` → `1`
- V3 hairpin healthz 含 `"status":"ok"` + `/api/v1/health` → `404`（T4 步 7 原样复跑，ECS 侧）
- V4 T3 自环四例期望值（T3 步 3 逐条）
- V5 未触顶吞吐 run（-windows 5,15,30,60）窗行数 = 4；phase-0/idle run 窗行数 = 1；各 run summary 行恰 1；**触顶 run 窗行数 = 实际执行窗数（含触顶窗本身，R3-3/B3-3）= 名义窗数 − summary `skipped`**
- V6 服务端日志按 path 分组计数（每网，**期望值由 T6 脚本按各 run summary 现算，R3-4**）：`/source` opened = Σ(该网全部合法 dl run 的实际执行窗数)、`/sink` 同、`/echo` = 2 + phase-0 合法重跑数；逐 run 对账「窗行数 + skipped = 名义窗数」——`remote`（XFF 真公网 IP）+ `docker logs -t` 时间戳归组（R2-6/B-R2-5；**hairpin 网的 XFF 恒为 ECS 公网 IP、无网间区分度——hairpin 仅一网无混淆，按 label/时间戳归组即可**；重跑以 label/台账为凭）
- V7 J1-J5 判定在 evidence 中逐条有数据支撑（引用 RAW 行）
- V8 LEAKS exit 0（T6 步 3 三重扫描）
- V9 对账：每网服务端 /source bytes_out 合计 ≥ 该网各 dl 窗 bytes 之和（R1-F11）
- 断言 FAIL 分诊协议（learnings 规则 E 逐字）：先复核期望值推导与基线，再裁定改实现或改断言；改断言必须留痕 + 分解。

## §7 风险登记

| # | 风险 | 触发 | 半径 | 可逆 | 处置 |
|---|---|---|---|---|---|
| R1 | KI-018 同型过滤命中自研 WS bulk | J1 FAIL | gate 不过→架构回炉（方向 A 重裁） | 可逆（实验无损） | 预定义出口：停矩阵、归档、上报；阴性即交付 |
| R2 | Caddy force-recreate 闪断波及在跑面 | T4 步 6 | 秒级，无在用依赖 | 可逆 | 错峰执行；`docker compose ps` 复核全栈回态 |
| R3 | sslip.io 解析失败/LE 证书异常 | 步 0 预检 | 全部实验阻塞 | 可逆 | `-resolve` 钉 IP 兜底；cert 异常查 caddy logs |
| R4 | 用户切换时序失配（蜂窝未切/未切回） | Run2 前后 | 采样污染 | 可逆 | 步 0 出口 IP 段断言硬门（Review Focus 5） |
| R5 | ECS 出站预算超 G7 | 误改 max-mib/重复跑/J5 预算升级 | 费用 | 可逆 | G7 硬顶 24GB（十进制，R3-6）；改动与重跑前均按实际已耗重算余量（R3-10） |
| R6 | coder/websocket 行为与预期差（控制帧处理/并发语义） | T1/T3 | 低 | 可逆 | 读泵/写泵契约已库无关化（§3.1）；自环四例兜底（含 idle 30s 保活实测，B3-7） |
| R7 | 断言期望值自身错误 | 任何 V* FAIL | 执行者误改实现 | - | §6 分诊协议 |
| R8 | B 端执行偏差（命令敲错/网络波动） | Run3 | 单网数据噪声 | 可逆 | README 命令逐字给定 + 显式 -label；异常重跑 ≤2 次，仍异常如实归档 |
| R9 | ECS 拉取基础镜像失败（Docker Hub 境内不可达） | T4 步 5 build | 部署阻塞 | 可逆 | daemon registry-mirrors 已配（ecs-environment.md）；仍失败 → 借任一可 build 机器 `docker save/scp` 载入（PM-1） |
| R10 | B 端 token 经回传渠道外泄 | Run3 回传 | G6 事故 | 换 token 可逆 | README 明写只回传窗行/汇总行（PM-3）；若泄 → ECS 重生成 token + 重启 m2relay |
| R11 | B 端 SmartScreen 拦截未签名 exe | Run3 | 单网阻塞 | 可逆 | README 附 SHA256 + 「仍要运行」指引（PM-4） |
| R12 | 蜂窝网 ifconfig.me 不可达/污染 | Run2 步 0 | 切网真实性门无输入 | 可逆 | 备源 cip.cc 两源一致才放行（PM-5） |

## §8 技能消费裁定（工序 4 彩排 Phase 2 回写；routing.yaml 为 2026-09-22 U-M1-02 旧表，与本任务域部分失配——逐条裁定如下，路由表重排挂 TODO）

| 任务 | 彩排建议 | 裁定 | 理由 |
|---|---|---|---|
| T1-T6 全部 | verification-before-completion | **采用**（已回写任务块） | plan 的 V1-V9 断言/预检硬门/分诊协议与该组件「证据先于宣称」铁律同构 |
| T1/T3/T4/T6 条件性 | systematic-debugging | **采用**（已回写，条件性消费） | §6 分诊协议同向：FAIL 先取证再改 |
| T1/T2/T3 commit 步 | code-review | **采用**（由 coding-forge 实现/审查分席承载，plan 不另排） | 对照契约矩阵逐字 diff 属审查分席职责 |
| 全任务 | tdd | **弃用** | 黑盒冒烟 + 自环 JSON 断言设计，无红绿循环场景；彩排弃用理由成立 |
| 路由表 | 旧表 task 域失配 | 记 TODO | `.caliber/routing.yaml` 按本单元任务域重排（独立小任务，不阻塞执行） |

## §9 总结行

- 工序：选材（learnings×4 + 测量程序 + 部署实况）→ 制坯 v1 → 轮 1 双声部（30 修复）→ 轮 2 双声部（20 修复，含 T6 复原/保活重设计/m2probe 更名）→ 轮 3 双声部（10 修复，J1 豁免/V5V6 现算）→ 3.5 闸口（PASS_WITH_MINOR，5×P3 清零）→ 工序 4 彩排（75 行困惑点 triage：溯源速查框 + 14 执行阻塞点全修）。
- 审计：`.caliber/review-logs/2026-09-23-u-m2-01-ws-relay-smoke-plan.md`；未决项：NO UNRESOLVED（G7 费用上界 24GB 与 coder/websocket、m2probe 更名两项选型随交付报告向用户披露，否决即小改）。
