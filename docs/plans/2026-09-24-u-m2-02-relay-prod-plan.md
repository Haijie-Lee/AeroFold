# U-M2-02 中继数据面生产化 plan（v2）

> 单元：U-M2-02（program: aerofold-m2）｜定级：L（caliber 1.5.4）｜引擎：coding-forge（代码主导+git）
> 工序 1 选材出处：SRS v0.9（docs/AeroFold-需求规格与技术架构方案.md，FR-8/FR-10/NFR-2.12-2.14/NFR-4.4/§4.1.10）；server/cmd/m2relay/main.go（2026-09-24 读）；server/go.mod（jwt/v5、prometheus 既有）；U-M2-01 result（F4 突发切流/D8 服务端真值/learnings 2026-09-23-ws-relay-keepalive-death-judgment）；tools/relayprobe/Cargo.toml（空 [workspace] 守卫）；known-issues（KI-008 不命中=auth 面、KI-017 入风险表 R8）；TODO 三条均不命中
> 执行期登记表（工序 1 第 5 条）：KI-008 触发词含「中继改造合并排期」→ 裁定不命中本 plan（对象是 device auth HTTP 限流面，属会合/联调单元），留痕于此；KI-017（sslip.io 域名/LE 限额）命中 → 风险表 R8

## §0 对齐快照（deep-probe L 全仪式产物，全文见 .caliber/exec/2026-09-24-u-m2-02-relay-prod-plan/stage1-alignment.md）

**目标重推**：m2relay → 生产 WS 中继数据面（票据配对、零解析哑管双向加密转发、写侧爬坡整形、计量钩子）；Rust 侧 Transport trait + relay transport 实现；wire 契约矩阵 + 共享测试向量防 Go↔Rust 漂移。会合/信令归 U-M2-03，本单元只出 ticket 交接面。

**道层条款**：价值排序 = 正确双向转发 > 速率验收诚实（C8）> 可运维可计量 > 绝对性能。不可妥协 = C3 零存储 / NFR-4.4 中继只见密文 / FR-10.8 降级不改授权 / 保活 15s+30s 入站断流口径 / 建连爬坡（1.2s/9MB 切流线）/ 计量 day-one。失败形状 = 静默低速 / 首秒突发被切 / Go↔Rust 契约漂移 / 慢客户端内存无界 / 成本黑洞。

**开放决策点+方案选定记录**（双轨对照全文见 stage1-alignment.md）：① 带内协议 → **零解析哑管**（数据=不透明密文、消息边界无语义；控制=close code 注册表 + 单一 CREDIT 帧 relay→client）；② 流控 → **CREDIT 单向字节信用**（解停读背压 vs 保活判死冲突）；③ E2E → **transport-relay 内 snow Noise_XX 握手**（prologue 绑 sid；中继只见密文是可上线前提）；④ Rust 落点 → **仓库根 workspace + crates/**（tools/ 空表守卫实证安全）；⑤ 票据 → **JWT HS256 能力票**（go.mod 既有 jwt/v5，U-M2-03 为唯一 minter，本单元 verify + dev 铸造 CLI）；⑥ E4 存量路径 env 门控保留（永不整形，标定仪器语义）。

**挂起项（带触发器）**：① 票据持有证明（device 签名）→ U-M2-03 身份面就位时；② QUIC transport 实现 → U-M2-05；③ 配额强制/成本熔断 → U-M2-06（本单元只留 QuotaChecker 接口位）；④ rate_hint 客户端策略学习 → U-M2-06（本单元只做 URL 参数 clamp）。

**前提清单**：U-M2-03 唯一 minter；FR-10.2 验收测整形速率+shaper 标注=C8 诚实口径；测试 ECS 出口帽 < 保底 5Mbps 属运营事实非缺陷；单进程会话不迁移（重启=会话失，客户端回信令面重取票）；零新增 Go 依赖；**执行机 Rust 工具链缺失（R1 审查实测 2026-09-24：无 cargo/rustc）→ T0 步 0 先装 rustup stable**。

## §0.5 编号速查与实施顺序

T0 tungstenite 库语义实证（含工具链安装）｜T1 契约矩阵+向量｜T2 relayticket｜T3 会话中枢｜T4 shaper｜T5 m2relay 装配+部署件｜T6 Rust workspace+wire｜T7 transport trait+relay 实现｜T8 ECS 全链自环+回归｜T9 CONVENTIONS.md 制宪
**实施顺序强制：T0 → T1 → T2 → T4 → T3 → T5 → T6 → T7 → T8 → T9**（T4 先于 T3：T3 编译依赖 Shaper 类型；T1 先于 T3/T6：向量是其测试输入）。

## §1 Global Constraints

- G1 E4 路径零回归：`M2RELAY_E4_PATHS=true` 且 token 非空时，source/sink/echo 行为与 U-M2-01 逐字兼容（m2probe 四自环例断言不变，出处见 T5）；默认（无 env）E4 关闭、空 token 不再 exit 2；**E4 路径永不整形**（标定仪器，U-M2-07 测裸管）
- G2 零新增 Go 依赖（shaper 手写令牌桶，不引 x/time；jwt/v5 与 prometheus 既有）
- G3 中继不解析 DATA 帧：WS 二进制数据消息内容对中继不透明；唯一带内消息 = 8 字节 CREDIT（方向仅 relay→client）
- G4 `M2RELAY_TICKET_KEY` 与票据不入 git/docs/日志/指标；日志只记 sid 前 8 hex + role + close code 名
- G5 帧区分不变量：**relay→client 方向，恰 8 字节的消息 ⇔ CREDIT；数据消息恒 ≥16 字节**（中继切块规划保证每块 ≥16B；尾块 <16B 滞留与后续字节合并；**唯一例外 = 流结束（对端关/EOF）时的残余尾块原样 flush**——此时对端读循环已退出，无误判窗口）。client→relay 方向无此约束（中继全读为数据）
- G6 保活口径：15s 探测 tick（pong 等待 10s）/ 30s 入站断流判死（ping RTT 不作判据，U-M2-01 F1-F3）；**stall 检测（15s 零排空）恒先于保活判死触发**
- G7 并发正确性：`go test -race` 全绿
- G8 每任务恰一个 commit，**显式路径暂存禁 `git add -A`**；message 前缀按域：`feat(m2relay)`（T2-T5）/`feat(transport)`（T6-T7）/`docs(wire)`（T0-T1）/`docs(conventions)`（T9）/`ops(m2relay)`（T8 不 commit，操作任务例外）
- G9 shaper 与 CREDIT 全参数 env 可调；默认值出厂（§3.6/§3.7）

## §2 Review Focus（审查注入点，≤5）

1. **停读背压 vs 保活判死冲突**（U-M2-01 同族 bug）：CREDIT 耗尽时中继读循环的处置必须不停读诚实客户端；stall 先于 keepalive 的时序——钉 T3/T5
2. **信用活性**（grant 丢失/双归零死锁）：CREDIT 补给节拍与溢出判定的向量级测试——钉 T5/T7
3. **契约漂移**（Go/Rust 两侧 close code/CREDIT/参数解码不一致）：共享向量双吃——钉 T1/T6
4. **慢消费者内存界**：池上界 + stall 判定 15s + 首灌 ≤ 池容——钉 T3
5. **E2E 密文性**：中继日志/指标不含 payload 与握手材料；握手失败不降级明文——钉 T7

## §3 契约矩阵（跨任务唯一真源）

### 3.1 端点与连接

| 项 | 值 |
|---|---|
| 配对端点 | `GET /m2relay/pair?ticket=<JWT>[&hint_mbps=<1..1000>]`（WS 升级；hint 缺省=不 clamp；越界 clamp 到界内） |
| 既有健康端点 | `/m2relay/healthz` 原样保留（不产 conn 日志） |
| E4 端点 | `/m2relay/{source,sink,echo}`：`M2RELAY_E4_PATHS=true` 且 token 非空才注册，行为逐字同 U-M2-01；否则 404 |
| WS 消息上限 | /pair 腿单消息 ≤4MiB：relay `SetReadLimit(4MiB)`；Rust 侧 tungstenite `max_message_size` 同值（T0 表定配置点） |
| TLS | Caddy 终结（沿用，Caddyfile 不改——/pair 已被 `/m2relay*` 覆盖）；metrics 不经 Caddy |

### 3.2 Ticket claims（JWT HS256；`server/internal/relayticket` 唯一定义点）

```json
{ "v":1, "sid":"<32 hex>", "role":"host"|"guest", "fp":"<≤64 字节不透明指纹>",
  "iat":<unix>, "exp":<unix>, "jti":"<随机>", "max_attach":<int> }
```
**relayticket.Verify 只做前四步**：alg==HS256 → 签名 → exp → sid/role 形态；第 5 步（该 sid attach 次数 < max_attach）是有状态检查，**由 Hub 承担**（失败→4005）。客户端取 sid：base64url（**unpadded、URL-safe——JWT 标准编码，标准 base64 引擎解码必失败，litmus#5**）解 JWT payload（不验签，仅用于 E2E prologue——R1-RA13）。
dev CLI `server/cmd/m2relay-ticket`：**缺省铸一对**（同 sid 的 host+guest 两张，stdout 两行 `HOST_TICKET=...`/`GUEST_TICKET=...`）；`-role host` 或 `-role guest` 时输出单行；`-sid <hex|auto>`、`-ttl 3600`、`-max-attach 16`；key 读 env。

### 3.3 会话生命周期

```
host attach ──→ 创建会话 → WAIT_PEER(≤ M2RELAY_WAIT_PEER_S，超时→host 关 4006，会话 GC)
             ──guest attach──→ RELAYED（双向管道+CREDIT 起灌+shaper 生效+客户端此时开始 E2E 握手）
guest 对未知/GC 后的 sid attach ──→ 关 4003（host 先到才建会话）
同 role 对非 TOMBSTONE 会话重复 attach ──→ 关 4005（R2-RB12）
任一腿【非正常】断（网络断/保活判死/协议关）──→ 对端关 4002 PEER_GONE；会话进 TOMBSTONE(M2RELAY_RESUME_GRACE_S)
             ──双腿在 grace 内各凭原票 re-attach（计 max_attach）──→ 重新 RELAYED（新 E2E 握手）
任一腿【干净】关（WS close 1000/1001）──→ 对端也以 1000 关（metrics reason=clean_peer），会话**即刻 GC 不进 TOMBSTONE**（R2-RB8）
grace 超时 / max_attach 耗尽 ──→ 会话 GC
relay 进程重启 ──→ 内存表清空，全部 attach 得 4003（客户端回 U-M2-03 信令面重取票，C3 代价）
```
attach 语义：一条 WS 腿 = 一次 attach。`relay_sessions_active` gauge 只计 WAIT_PEER+RELAYED 两态（R2-RB8）。

### 3.4 CREDIT 帧（v1 冻结；唯一带内消息；方向仅 relay→client）

WS BINARY 帧恰 8 字节：`[0x01][credit:u56 big-endian]`（credit = 本次**新增**可发送字节数，非累计）。客户端累计发送超累计授予 → 中继关 **4000 CREDIT_OVERFLOW**。
授予节奏：attach RELAYED 时双腿各首灌 **min(BURST, POOL_CAP)**（默认 min(4MiB,2MiB)=2MiB，恒 ≤ 池容——R1-RA4）；此后每 1s 授予 **对端腿 shaper 的 rate(t)×1s**（下限 0；**不消耗 shaper 桶 token**——桶 token 只被「向该腿的写泵」消耗，R1-RA5）。每腿一个 Shaper 实例。
计量：`relay_leg_bytes_total` 只计**数据字节**，CREDIT 帧不计（R1-RA12）。**E2E 握手消息与密文 tag 属管道数据，计入**（R2-RB1——故计量断言为有界区间，见 V4）。向量 `wire/vectors/credit.json`：4096KB 编码 hex `0100000000400000`；首灌 2MiB 编码 hex `0100000000200000`（R2-RB3）。

### 3.5 WS close code 注册表（relay→client；向量 `wire/vectors/closecodes.json`，hex=u16 大端 2 字节，如 4000→`0fa0`）

| code | 名 | 语义 |
|---|---|---|
| 4000 | CREDIT_OVERFLOW | 客户端超信用发送 |
| 4001 | SLOW_CONSUMER | 会话池滞留且 ≥M2RELAY_STALL_S 零排空（双腿同关） |
| 4002 | PEER_GONE | 对端腿断（含对端被 CGNAT 切） |
| 4003 | SESSION_EXPIRED | ticket exp 到期 / sid 未知或已 GC / 进程重启后重挂 |
| 4004 | TICKET_INVALID | 验签/claims 失败 |
| 4005 | SLOT_CONFLICT | max_attach 耗尽（Hub 检查，见 3.2） |
| 4006 | WAIT_PEER_TIMEOUT | host 等待对端超时 |
| 4007 | SERVER_SHUTDOWN | 优雅停机 |
| 4008 | KEEPALIVE_TIMEOUT | 腿保活判死（入站断流 ≥30s；R2-RB14） |
client→relay 仅允许 1000/1001。**stall(15s) 恒先于保活判死(30s) 触发**——停读-保活冲突的时序解（R1）。

### 3.6 shaper（写侧令牌桶，爬坡；**只绑 /pair 会话腿，每腿一个实例；E4 路径永不整形**）

公式：速率(t) = min(MAX, R0 + RAMP×t)。令牌桶：**桶容量 = BURST（4096KB）；初始水位 = R0 首秒额度（R0/8 = 750,000 字节），非满水位**；此后按速率(t) 注入、桶容量封顶。首秒总放行 = 初始水位 + 首秒注入 ≈ 750,000 + 812,500 ≈ **1.56MB ≪ 9MB 切流线**（U-M2-01 实测 2026-09-24；R1-RA18 口径）。BURST 只限制停顿后一次可补的量（抖动恢复）。R0=M2RELAY_SHAPER_R0_MBPS=6、RAMP=M2RELAY_SHAPER_RAMP_KBPS_PER_S=1000（**KBPS=千比特：1000 kbps/s = 125,000 B/s²——T4 积分 990,000 即此口径，勿读成千字节（litmus#4）**）、MAX=M2RELAY_SHAPER_MAX_MBPS=0(不设限)、`M2RELAY_SHAPER_ENABLED` 默认 true。手写实现（G2）。

### 3.7 env 总表

`M2RELAY_ADDR`(:8084)、`M2RELAY_TOKEN`(E4 门控)、`M2RELAY_E4_PATHS`(false)、`M2RELAY_TICKET_KEY`(空→/pair 503 文本 `ticket key not configured`)、`M2RELAY_SHAPER_ENABLED`(true)、`M2RELAY_SHAPER_R0_MBPS`(6)、`M2RELAY_SHAPER_BURST_KB`(4096)、`M2RELAY_SHAPER_RAMP_KBPS_PER_S`(1000)、`M2RELAY_SHAPER_MAX_MBPS`(0)、`M2RELAY_POOL_CAP_KB`(2048)、`M2RELAY_STALL_S`(15)、`M2RELAY_WAIT_PEER_S`(120)、`M2RELAY_RESUME_GRACE_S`(60)、`M2RELAY_METRICS_ADDR`(127.0.0.1:9094，空=禁；**容器态 compose 覆盖为 0.0.0.0:9094**——容器内绑 lo 端口映射不可达，R1-RA9/B7)。

### 3.8 指标（Prometheus；禁 session_id 标签；字节计数只含数据帧，CREDIT 不计）

`relay_sessions_active`(gauge，只计 WAIT_PEER+RELAYED)、`relay_sessions_created_total`、`relay_session_close_total{reason}`(reason∈3.5 名+`normal`+`clean_peer`)、`relay_leg_bytes_total{role,dir}`(dir∈ingress|egress；**{host,guest}×{ingress,egress} 四组合启动时预初始化为 0**——带标签 counter 首观测前无序列，R2-RB7)、`relay_shaper_wait_seconds_total`、`relay_credit_overflow_total`。

### 3.9 Rust 侧（阶段 4 消费面）

根 `Cargo.toml` workspace：`crates/aerofold-transport`（`trait Transport { async fn connect(opts: ConnectOpts) -> Result<Box<dyn TransportConn>, TransportError> }` 工厂面、`trait TransportConn: AsyncRead + AsyncWrite { fn stats(&self) -> ConnStats }`、`ConnectOpts{url, ticket, hint_mbps: Option<u16>, resolve: Option<IpAddr>}`、`TransportError{Upgrade|Handshake|Credit|Closed(CloseCode)|Io|Timeout}`、`ConnStats{bytes_in: u64, bytes_out: u64}`——R1-RA21）、`crates/aerofold-transport-relay`（tokio-tungstenite + rustls 实现：credit 记账、snow Noise_XX、重挂助手、`conformance` example）、`crates/aerofold-wire`（CREDIT 编解码 + close code 表，**测试消费 `../../wire/vectors/*.json`**）。Transport 契约 = 「机密、认证的字节流」（AsyncRead+AsyncWrite），QUIC 未来实现同契约。客户端 sid 来源：base64url（unpadded）解 JWT payload 取 sid（不验签，R1-RA13；litmus#5 同口径）。**Noise_XX 角色契约：initiator=host、responder=guest（由 ticket role claim 推导）——跨端握手参数唯一真源在本行（exit-gate EG-4 补），T1 文档收录此行（Go 侧标注「端到端仅客户端实现，中继零解析无 Go 实现点」）、T7 按此实现**。**prologue 的 sid_bytes = sid 32 字符 hex 的 ASCII 原文（不做 hex 解码为 16 字节——litmus#12 钉形）**。

### 3.10 交接面（喂 U-M2-03）

`SessionOffer` 字段清单：sid、host_ticket、guest_ticket、E2E keying 引用（预留）、rate_hint。U-M2-03 = 唯一 minter；本单元 verify-only + dev CLI。

## §4 任务块

### T0 Rust WS crate 库语义实证表（**步 0 = 工具链安装**）
画像: 性质=调研; 难度=判断; 领域词=[rust, tokio-tungstenite, 库语义, 实证, rustup]
步骤：**步 0**（执行机实测无 cargo/rustc，R1-RA3）：安装 rustup stable（rustup-init.exe 或 `winget install Rustlang.Rustup`），`cargo --version` 验证并记录版本行。步 1：`cargo new "${TEMP:-/tmp}/wsprobe-pin" --lib`（**Git Bash 语法——执行者 shell 为 bash，`%TEMP%` 不展开且反斜杠被吃，EG-7 修**）建一次性 scratch crate（不入仓不 commit——仓库根无 Cargo.toml，`cargo add` 无 manifest 会报错，R2-RB9），在其中 `cargo add` 钉版并逐字记录（记录落点=附录 A 头部版本表——T6/T7 回取，litmus#7）：**tokio-tungstenite（features=["rustls-tls-webpki-roots"]）、snow、futures、base64 四件**（版本 = 执行时最新 stable；R2-RC7）后 **`cargo fetch`（litmus#3：cargo add 不下载源码包，不 fetch 则 registry/src 为空目录）**。步 2：实读该版本源码（`~/.cargo/registry/src/` 下对应版本目录），产出语义表落 `docs/architecture/wire-contract-relay.md` **附录 A**：①默认 max_message_size/max_frame_size 与配置点 ②permessage-deflate 是否默认协商（feature 门控?）③close 握手语义与超时 ④读取消语义（drop future = ?）⑤Write/Poll 并发语义 ⑥与 coder/websocket 已实证表（learnings 2026-09-23）逐条对照。每条：结论+源码文件证据；疑点跑最小探针程序实测。
验证期望：附录 A 每行含「结论+源码出处」≥6 行；`grep -c '结论' docs/architecture/wire-contract-relay.md` ≥6（行数，先跑基线再写期望——learnings 规则 C）；`cargo --version` 输出已记录；四依赖版本已记录。
Interfaces: Produces 附录 A（T7 消费）+ 工具链（T6/T7 前提）。

### T1 wire 契约矩阵文档 + 共享测试向量
画像: 性质=文档; 难度=判断; 领域词=[wire contract, 契约矩阵, 测试向量, Go-Rust]
步骤：**在 T0 已建的 `docs/architecture/wire-contract-relay.md` 上追加正文节（保留附录 A 原样，R1-RA6/B12）**：§3 全契约逐条 + 每行标 Go 实现点/Rust 实现点/向量标识（**=向量文件 `name` 字段值，litmus#14 钉义**）；G5 帧区分不变量单列一节。写 `wire/vectors/credit.json`（≥6 向量：v1 零值/4096KB→hex `0100000000400000`/**首灌 2MiB→`0100000000200000`**/2^56-1→`01ffffffffffffff`/错 ver=0x02 拒绝/7 字节截断拒绝）与 `wire/vectors/closecodes.json`（3.5 全表**含 4008**；**schema = `{"code":4000,"name":"CREDIT_OVERFLOW","hex":"0fa0"}`，hex=u16 大端 2 字节**——R1-RA22）。credit.json schema：`{"name","hex","expect":"accept|reject","note"}`。
验证期望：`test -f wire/vectors/credit.json && test -f wire/vectors/closecodes.json`；python json.load 两文件 exit 0；credit.json 向量数 ≥6（python 计数）；`grep -c '0100000000400000' docs/architecture/wire-contract-relay.md wire/vectors/credit.json` 各 ≥1 且 `grep -c '0100000000200000' wire/vectors/credit.json` ≥1（**16 字符字面量，R1-RA2/B1；首灌向量 R2-RB3**）；`grep -c '4000' docs/architecture/wire-contract-relay.md` ≥1。
Interfaces: Produces 向量文件（T3/T5/T6 消费）+ 文档正文（U-M2-03 权威）。

### T2 relayticket 包 + dev CLI
画像: 性质=新增; 难度=集成; 领域词=[go, jwt, hs256, 票据, cli]
步骤：新建 `server/internal/relayticket`：`Claims` 结构（3.2 逐字）、`Mint(key, Claims) (string, error)`、`Verify(key, token) (Claims, error)`（**只做前四步**，3.2；alg 钉 HS256 拒绝 none/其他）。新建 `server/cmd/m2relay-ticket/main.go`（**缺省铸一对两行输出；`-role` 给定则单行**——R1-RA17/B4；`-sid <hex|auto>`、`-ttl 3600`、`-max-attach 16`；**`fp` 缺省=随机 16 字节 hex（litmus#11：CLI 铸造取值钉死）**；key 读 env）。表驱动测试：过期/malformed/错 alg/错 key/claims 形态边界（≥8 用例）。
验证期望：`cd server && go test -race ./internal/relayticket/` 全 PASS；`go vet ./internal/relayticket/ ./cmd/m2relay-ticket/` 干净；`go build ./cmd/m2relay-ticket/` 产出可执行；手工 `M2RELAY_TICKET_KEY=$(printf 'a%.0s' {1..32}) go run ./cmd/m2relay-ticket -ttl 60` 输出两行 TICKET（值不落任何文件）。
Interfaces: Produces `relayticket.Verify`（T5 消费）、CLI（T8 消费）。

### T4 爬坡令牌桶 shaper（**先于 T3 实施**）
画像: 性质=新增; 难度=集成; 领域词=[go, token bucket, rate limit, 爬坡]
步骤：`server/internal/relay/shaper.go`：`Shaper{R0,Ramp,Burst,Max}`（字节域单位）+ `Take(n, now) (granted int64, wait time.Duration)` 与 `Wait(ctx, n)`（定时器驱动）；3.6 全语义（初始水位 750,000、桶容量 BURST 封顶、按速率(t) 注入）。单测（fake clock 表驱动）：t=0 全速 Take(4MB) → granted ≤ 初始水位+爬坡注入（**逐字断言 ≤1_600_000**——R0-F1 修正 + R1-RA18 口径；不得放行满桶 4MB）、t=1.2s 累计 **≤1_740_000**（=750,000+∫₀^1.2(750,000+125,000t)dt=750,000+990,000，逐字钉——R2-RB15）、速率单调不减（R2-RC10）、MAX clamp、停顿 10s 后单次 Take ≤ BURST、并发 Take race、ctx 取消即返（7 个具名用例 = 门槛 7）。
验证期望：`go test -race -run TestShaper ./internal/relay/` 全 PASS；「≤1_600_000」与「≤1_740_000」两断言逐字在案。
Interfaces: Produces `Shaper`（T3/T5 消费）。

### T3 会话中枢 internal/relay（依赖 T4 Shaper 类型）
画像: 性质=新增; 难度=集成; 领域词=[go, websocket, session, 并发, 有界队列]
步骤：新建 `server/internal/relay`：`Hub`（Attach/Reattach/Close，3.3 状态机：会话表仅 host attach 创建、guest 未知 sid→4003、**同 role 对非 TOMBSTONE 会话重复 attach→4005（R2-RB12）**、**干净关→对端 1000+即刻 GC（R2-RB8）**、WAIT_PEER/RELAYED/TOMBSTONE、wait-peer 与 grace 定时器、**attach 计数检查在本层**→4005）、`leg`（读泵：入站数据字节计数→池 + creditLeft 扣减；写泵：池→Shaper→对端写 + relay→client 方向**切块规划保证每块 ≥16B、尾块 <16B 滞留合并、流结束残余原样 flush（G5 唯一例外，R2-RB10）**、SetReadLimit(4MiB)）、池上界 PoolCap（满→停读该腿=对违例者背压；诚实客户端由 CREDIT 先行限流，池满即 R1 时序断言窗口）、stall 探测（池滞留零排空 ≥Stall → 双腿 4001，**先于保活 30s**）、保活（15s ping tick/pong 等待 10s（现实现常量 pingWait，R1-B9）/入站断流 30s 判死→**关 4008 KEEPALIVE_TIMEOUT（R2-RB14）**——逐字继承 main.go 现模式含 harmless() 哨兵）、CREDIT 记账（授予 +；读入数据 -；超累计→4000）+ **CREDIT 授予泵节拍测试（=对端腿 rate(t) 序列、下限 0、不耗桶 token——R2-RB16，fake clock 连续 3s 断言）**、close code 常量（3.5 含 4008）。单测：状态机全迁移（host-first 建会话/guest-first→4003/同 role 重复→4005/re-attach 恢复/grace 超时/attach 耗尽 4005/重启语义 4003/干净关→对端 1000+即刻 GC）、credit 序列（首灌 min(BURST,POOL_CAP)=2MiB 向量 `0100000000200000`/用尽/溢出 4000——向量对齐 T1 credit.json）、stall→4001 时序（fake clock，**断言 15s<30s 窗口内触发**——R1）、池满违例背压 + 该窗口内保活不误杀（R1 核心断言）、双腿并发字节搬运完整性（随机 1MB 模式不变形 + relay→client 重切 ≥16B 不变量 + **首块 <16B 滞留合并 / 流结束残余 flush 两边界用例（R2-RB10）**）。`-race` 必跑（≥12 用例）。
验证期望：`cd server && go test -race ./internal/relay/` 全 PASS；`go vet ./internal/relay/` 干净。
Interfaces: Consumes T2 Claims（前四步 Verify）、T4 Shaper、T1 向量；Produces `Hub`（**含 `GrantTick()`——litmus#6**）/close code 常量（T5 消费）。

### T5 m2relay 装配 + 部署件
画像: 性质=重构; 难度=集成; 领域词=[go, websocket, caddy, compose, prometheus]
步骤：改 `server/cmd/m2relay/main.go`：路由注册表化（E4 三路径按 3.1 门控；`/pair` 新增：`hint_mbps` 解析并 **clamp 到 [1,1000]** 入会话存而不用——本单元不消费，clamp 值经 §3.10 SessionOffer.rate_hint 交 U-M2-03 下发、策略学习归 U-M2-06（N2 修：与 §0 挂起④ 口径统一））；hub/shaper/metrics 装配（3.7 env 全表；TICKET_KEY 空 → /pair HTTP 503 文本 `ticket key not configured`；**四标签组合 {host,guest}×{ingress,egress} 启动预初始化为 0（R2-RB7）**）；CREDIT 泵（**泵体=T3 `Hub.GrantTick()`，T5 只挂 1s ticker 调用——litmus#6 钉落点防双写**；每 1s 授予=对端腿 shaper rate(t)×1s，8 字节帧 3.4，不耗桶 token）；SIGTERM/INT 处理（stdlib signal.Notify，G2 不破）：向全部在途腿（WAIT_PEER+RELAYED）广播 **4007 SERVER_SHUTDOWN** → 会话即刻 GC（同 3.3 干净关口径，不进 TOMBSTONE）→ drain ≤5s → 退出——EG-6 修，4007 不做永不发出的死注册）；conn 日志行沿用现格式 + `sid=%.8s role=%s close=%s`（**precision 截断，R1-RA11**）；metrics handler（3.8，独立 mux 监听 METRICS_ADDR，测试用 `prometheus/client_golang/prometheus/testutil`——R1-RA20③）。改 `server/compose.yaml`：m2relay env 透传 **TICKET_KEY/SHAPER_*/POOL_CAP/STALL/WAIT_PEER/RESUME_GRACE/E4_PATHS/TOKEN/METRICS_ADDR（容器态默认 0.0.0.0:9094）**（R1-RA10）+ `127.0.0.1:9094:9094` 端口。E4 回归（本地标定态）：`M2RELAY_E4_PATHS=true M2RELAY_TOKEN=devtok M2RELAY_ADDR=:18084`（R1-B6）起实例 A，跑 U-M2-01 四自环例——**命令与期望值出处 = docs/plans/2026-09-23-u-m2-01-ws-relay-smoke-plan.md §4 T3 步 3（逐字），m2probe.exe 复用 .caliber/exec/2026-09-23-u-m2-01-ws-relay-smoke-plan/m2probe.exe**（R1-RA25；**cwd=tools/m2probe——四例命令含相对路径，litmus#10 钉执行目录**）；另起实例 B：默认 env + `M2RELAY_METRICS_ADDR=`（**空=禁——EG-2 修：否则 B 与 A 抢 9094 端口 bind 冲突起不来**），即 E4 关闭态 + metrics 禁用，**对 `http://127.0.0.1:8084`（B 默认口）断言三路径 404**（R2-RC2：断言对象=关闭态实例；E4 为 source/sink/echo 三路径——「四自环例」是例数不是路径数）。
验证期望：`go test -race ./cmd/m2relay/ ./internal/relay/` 全 PASS；四自环例输出与 U-M2-01 期望逐字一致且 EXIT=0；实例 A 进程内空 key 场景单测：`M2RELAY_TICKET_KEY=`（空，R1-B5/RA20②）时 /pair 返回 503 文本 `ticket key not configured`（httptest 断言，非 curl 实例——**实例 A 的 TICKET_KEY 同为空：对 `http://127.0.0.1:18084/m2relay/pair` Upgrade 前探亦 → 503**，R2-RC1 修：端口与实例对齐）；**实例 A** 的 metrics 抓取含 `relay_leg_bytes_total` 四组合序列（预初始化，R2-RB7；抓取对象=A，B 无 metrics）；CREDIT 泵节拍断言引用 T3 fake-clock 用例（连续 3 个 1s 授予值 == 对端腿 shaper rate(t)×1s 序列、桶水位不减——R2-RB16，T5 验收确认该用例存在且 PASS）；`go vet ./cmd/m2relay/` 干净。
Interfaces: Consumes T2/T3/T4；Produces 部署面（T8 消费）。

### T6 Rust workspace + aerofold-wire
画像: 性质=新增; 难度=集成; 领域词=[rust, workspace, wire, codec, 向量]
步骤：根 `Cargo.toml`（`[workspace] members=["crates/*"] resolver="2"`）；`.gitignore` 增 `/target/`（R1-RA14）；`crates/aerofold-wire`：`CREDIT_FRAME_LEN=8`、`decode_credit(&[u8]) -> Result<u64, WireError>`（ver!=1/长度!=8 → Err）、`encode_credit(u64)->[u8;8]`、`CloseCode` 枚举（4000-4008 专名，含 4008 KEEPALIVE_TIMEOUT——R2：与 §3.5 九行全表一致，closecodes.json 亦含 4008 行）+ `u16` 互转 + `hex()`（大端 2 字节）；单元测试 **读 `../../wire/vectors/credit.json` 逐向量断言 accept/reject、closecodes.json 全表 round-trip**（含 hex 字段比对）。版本钉：T0 步 1 记录的 tokio-tungstenite 版本写入根 Cargo.toml **`[workspace.dependencies]`**（crate 侧 `tokio-tungstenite = { workspace = true }` 引用；same-minor——litmus#8 钉写入形态）。
验证期望：`cargo test -p aerofold-wire` 全 PASS（向量数 = T1 计数逐字）；`cargo metadata --no-deps` 断言不含 relayprobe/pairprobe（tools 未收编）。
Interfaces: Consumes T1 向量；Produces wire 类型（T7 消费）。

### T7 aerofold-transport trait + transport-relay 实现
画像: 性质=新增; 难度=判断; 领域词=[rust, tokio, tungstenite, noise, snow, transport]
步骤：`crates/aerofold-transport`：3.9 全部类型（Transport 工厂 trait、TransportConn: AsyncRead+AsyncWrite+stats、ConnectOpts、TransportError、ConnStats{bytes_in,bytes_out}）。`crates/aerofold-transport-relay`（T0 语义表约束下实现）：connect（WS+rustls webpki-roots；resolve=TCP 直拨钉 IP；tungstenite max_message_size=4MiB、deflate 关）→ sid 提取（JWT payload base64 解码，不验签）→ CREDIT 记账（发送窗口=creditLeft；发送前检查、收到 CREDIT 帧即 +；本地先拒防溢出）→ E2E（snow Noise_XX，prologue=`b"aerofold-relay-v1"+sid 的 32 字符 hex ASCII 原文`——§3.9 litmus#12 同口径，握手超时 10s，失败=TransportError::Handshake **硬失败不降级明文**）→ 暴露 AsyncRead/AsyncWrite 加密流；重挂助手 `reattach()`（同 ticket 重连；内置空闲看门狗：credit 为 0 且无入站数据 ≥45s → 主动断开重挂——空池饿死兜底，R1-RA16；**「数据」只计 >8B 非 CREDIT 消息——8B CREDIT 帧不重置看门狗，否则泵每 1s 的 0 值授予使其永不触发，R2-RB13**）。**先建 fake relay 测试件**（内存 WS server：授 CREDIT/回数据/发 close code 序列；**爬坡用例模式下其发送侧按 §3.6 复刻整形注入，测试数据每腿 ≥4MiB 使整形真正绑定——EG-3 修**）覆盖：credit 序列（含向量）、4002/4001/4003 关闭映射 TransportError::Closed(code)、握手失败不泄明文（fake 中继断言读到的字节非明文——R5）、重挂、**首秒爬坡断言（口径钉死，EG-3 修）：每腿「接收」方向 0–1s 计 ≤1_600_000**（=T4 单腿 t=1s 上界，双腿合计口径 ≤3_200_000——R2-RC12 钉值；**发送方向不设此断言：首灌 credit 2MiB/腿合法，按发送口径断言必假红**；**t=0 = attach 进入 RELAYED 时刻（shaper 与会话同生）而非 E2E 握手完成时刻——握手期桶在积攒，选错起点假红（litmus#1）；「接收」计数只计数据消息字节，8B CREDIT 帧不计（与 §3.4 计量口径一致，首灌 2MiB 单帧即超界）**）、**握手超时（fake relay 完成 WS 升级后不回 Noise 首消息 → 10s 触发 TransportError::Handshake——R2-RC10）**。`examples/conformance.rs`：**CLI 面 = `--url <wss> --host-ticket-env <ENV名> --guest-ticket-env <ENV名> --mib <n> --json`（票经环境变量传入不入 argv，R1-RA24）**；流程 attach×2→E2E→双向 n MiB 模式校验（**发送块 64KiB 定长、尾块不足原样发——客户端消息 ≥16B 恒成立（G5 客户端侧），尾 flush 例外属流结束侧**）→close；输出 JSON 各项 PASS/FAIL（含首秒爬坡断言项：口径=每腿接收 0–1s ≤1_600_000，**仅当 `--mib ≥8` 时非空洞——1MiB 总量首秒内跑完则任何上界恒真，EG-3 修**）。依赖版本 = T0 钉版（tokio-tungstenite、snow、futures、base64）。
验证期望：`cargo test -p aerofold-transport-relay -p aerofold-transport` 全 PASS（≥8 用例）；`cargo build --example conformance` 成功；fake-relay 明文断言用例在案（R5）；T0 语义表每条疑点在代码注释或测试有对应处置。
Interfaces: Consumes T0 表/T6 wire；Produces conformance example（T8 消费）+ Transport 公共契约（U-M2-05 挂点）。

### T8 ECS 部署 + 全链自环 + 回归
画像: 性质=操作; 难度=集成; 领域词=[ecs, deploy, selfloop, conformance]
步骤：**总则（R2-RB5）**：本块 `ssh ecs-prod` 均为 `~/.ssh/config` 别名调用（U-M2-01 T4 实测在位）；远程复合命令一律「单引号整体包裹 + 先 `cd /opt/aerofold/server` 再执行」；判据 curl 一律 ECS 侧执行（本机 Win10 curl=Schannel 禁作判据——U-M2-01 R1-F15 继承），下文不再逐条标注。① 备份：`ssh ecs-prod 'mkdir -p /opt/aerofold/backup-m2b && cp -a /opt/aerofold/server/compose.yaml /opt/aerofold/server/Caddyfile /opt/aerofold/backup-m2b/'`（回滚 = cp 回 + `docker compose --profile m2relay up -d`，**本步骤内即回滚锚，R1-B3/RA20①**）；② ECS 生成 key（幂等）：`ssh ecs-prod 'grep -q "^M2RELAY_TICKET_KEY=" /opt/aerofold/server/.env || printf "M2RELAY_TICKET_KEY=%s\n" "$(openssl rand -hex 32)" >> /opt/aerofold/server/.env'`（**printf 带键名前缀+尾换行——R2-RB2/RC3**；值不回显不落盘——G4）；③ 传输合并（Go 面三条命令逐字 = U-M2-01 plan T4 步 2-3——R2-RB4 修指针；**Rust 面补第二包——EG-1 P1 修：⑤ 的 ECS docker 构建要求 /opt/aerofold 下有根 `Cargo.toml`+`crates/`，而 U-M2-01 只传过 `server/`，缺此包字面执行必败于找不到 manifest**）：`git archive HEAD server/ | gzip > /tmp/m2b.tgz` → `scp /tmp/m2b.tgz ecs-prod:/tmp/` → `ssh ecs-prod 'tar xzf /tmp/m2b.tgz -C /opt/aerofold'`（tar -C 原地合并，禁 mv 进非空目录；.env 不在 archive 内不受影响）→ `git archive HEAD Cargo.toml crates/ wire/ | gzip > /tmp/m2b-rs.tgz` → `scp /tmp/m2b-rs.tgz ecs-prod:/tmp/` → `ssh ecs-prod 'tar xzf /tmp/m2b-rs.tgz -C /opt/aerofold'` → `ssh ecs-prod 'cd /opt/aerofold/server && docker compose --profile m2relay config >/dev/null && echo CFG_OK'` → `CFG_OK` → `ssh ecs-prod 'cd /opt/aerofold/server && docker compose --profile m2relay up -d --build m2relay'` → `ssh ecs-prod 'curl -s https://203-0-113-10.sslip.io/m2relay/healthz'` 含 `"status":"ok"`，且 `ssh ecs-prod 'curl -s 127.0.0.1:9094/metrics'` 含 `relay_leg_bytes_total` 四组合序列（R2-RB7）；④ 票据（**key 通道 ECS→本地：ssh sed 取值入本地 shell 变量——R2-RB11/RC4/RC11**）：`K=$(ssh ecs-prod "sed -n 's/^M2RELAY_TICKET_KEY=//p' /opt/aerofold/server/.env")` → `cd server && eval "$(M2RELAY_TICKET_KEY="$K" go run ./cmd/m2relay-ticket -ttl 1800)"` → 得 `$HOST_TICKET`/`$GUEST_TICKET`（CLI 输出 `HOST_TICKET=…`/`GUEST_TICKET=…` 两行赋值形态逐字 eval——3.2；JWT 为 base64url 无 shell 危险字符；值只在 shell 变量，不落盘不进台账——G4）；⑤ conformance（**先本地后 ECS、顺序固定——⑥ 夹取区间要求**；**ECS 侧不做本机交叉编译：linux 目标缺 linker 不可靠，R2-RC6，沿 U-M1-06 Q6 先例 ECS docker 内构建**）：本地（cwd=仓库根）`cargo build --release --example conformance -p aerofold-transport-relay` → `HOST_TICKET="$HOST_TICKET" GUEST_TICKET="$GUEST_TICKET" target/release/examples/conformance --url wss://203-0-113-10.sslip.io/m2relay/pair --host-ticket-env HOST_TICKET --guest-ticket-env GUEST_TICKET --mib 1 --json`（**--mib 1 显式——R2-RC5，与 ⑥ 计量口径一致**；本地跑 FAIL 且形态=握手过后 IO 中断（unexpected EOF/ConnectionReset、模式校验项未达）→ 复现 1 次确认后按 learnings/2026-09-23-domestic-tls-interference-diagnosis 判别链归因，允许本地降级为 T7 fake-relay 内存自环并在证据注明「证据降级」——EG-10 修（ECS 跑不受此档，为验收权威；**降级证据形态=litmus#9：`cargo test -p aerofold-transport-relay` 全 PASS 输出（含爬坡/重挂/关闭映射用例）作为本地半边证据 + 降级注明一行**））；ECS 侧 `ssh ecs-prod "HOST_TICKET='$HOST_TICKET' GUEST_TICKET='$GUEST_TICKET' docker run --rm --network host -v /opt/aerofold:/ao -w /ao -e HOST_TICKET -e GUEST_TICKET rust:1-bookworm sh -c 'echo W3NvdXJjZS5jcmF0ZXMtaW9dCnJlcGxhY2Utd2l0aCA9ICdyc3Byb3h5LXNwYXJzZScKW3NvdXJjZS5yc3Byb3h5LXNwYXJzZV0KcmVnaXN0cnkgPSAnc3BhcnNlK2h0dHBzOi8vcnNwcm94eS5jbi9pbmRleC8nCg== | base64 -d > /usr/local/cargo/config.toml && cargo build --release --example conformance -p aerofold-transport-relay && ./target/release/examples/conformance --url wss://203-0-113-10.sslip.io/m2relay/pair --host-ticket-env HOST_TICKET --guest-ticket-env GUEST_TICKET --mib 1 --json'"`（**票经本地双引号展开→远程 env 前缀→docker -e 三跳注入，全程不入 argv 不落盘**；**镜像 rust:1-bookworm（U-M1-06 已预拉在位）——EG-5 修，免新拉 slim；build 前先写 rsproxy 镜像配置到 `$CARGO_HOME`（=/usr/local/cargo/config.toml；写 /root/.cargo 会被 cargo 忽略——U-M1-06 Q6 ③ 实证坑；内容逐字=U-M1-06 Q6 ③ rsproxy-sparse 段，经 base64 内联规避三层引号嵌套；cargo 下载挂死处置同段：apt 60s 无进展式判据不适用，重试 1 次仍挂→按 **U-M2-01 plan §7 风险登记 R9** 处置（daemon registry-mirrors）+ 复测 `curl -sI https://rsproxy.cn`——N1 修：指针不指本 plan §6 R9（那是 max_attach 行））；⑥ 计量的运行即本次 `--mib 1`）；**爬坡独立跑（EG-3 修，⑥ 收口快照之后执行、不落入计量区间）**：同形 docker run 再跑一次 `--mib 8 --json`（target 持久化于 /ao bind mount，增量构建秒级），断言其 JSON 首秒爬坡项 PASS——1MiB 跑爬坡项恒真空洞，8MiB 才使整形绑定；⑥ 计量断言（**ECS 侧那次运行前后各一次 metrics 快照夹取，本地跑不得落入区间**）：`ssh ecs-prod 'curl -s 127.0.0.1:9094/metrics'`：`relay_leg_bytes_total{dir="ingress"}` **role=host 与 role=guest 两序列求和**后的差值 ∈ **[2,097,152, 2,100,000]**（**逐序列断言必假红：每序列各 ≈1,049,xxx 低于下界——EG-8 修**；双向各 1MiB 净荷 + E2E 握手消息与密文 tag 属管道数据计入——有界断言，R2-RB1；egress 同口径同区间）、`relay_sessions_active` 回落 0；⑦ E4 关闭态断言（ECS 生产态默认关）：ECS 侧 curl WebSocket Upgrade 探 `/m2relay/source` → `404`；⑧ shaper 生效：conformance 运行后 `relay_shaper_wait_seconds_total` 快照值 >0（累计计数器，无需 diff——litmus#13 钉时机）。
验证期望：conformance JSON 全 PASS（本地+ECS 双跑；**本地跑按 ⑤/V3 的 EG-10 降级档除外——N4 修**）；⑥ 差值 ∈ **[2,097,152, 2,100,000]**（role 两序列求和，同 ⑥/V4 口径——此行原残留精确断言旧口径，随 N4 一并订正）；⑦ 404；⑧ >0；E4 开启态四例已在 T5 本地完成（G1），ECS 侧不开启（生产态）。
Interfaces: Consumes T5 部署面/T7 example/T2 CLI。

### T9 CONVENTIONS.md 制宪
画像: 性质=文档; 难度=判断; 领域词=[conventions, 治理, 制宪]
步骤：按模板 `C:\Users\Administrator\.zcode\cli\plugins\cache\campaign-suite\campaign\0.5.0\conventions\engineering-conventions-template.md`（R1-RA19 实测路径）产出工程根 CONVENTIONS.md（≤30 行硬顶）：语言/错误处理/日志/测试纪律四节，从本仓既有实践提炼（Go: slog+typed error+表驱动+race；Rust: anyhow+tokio；契约：docs/architecture 单页+向量双吃；验证：自环+ECS 实测+服务端真值 D8）。
验证期望：`test -f CONVENTIONS.md` 且 `wc -l` ≤30（与硬顶统一——R2-RC9；写入须以换行结尾，防 wc 尾行吞计）；program.py 下单元 brief 自动携带（下一单元验证）。
Interfaces: Produces 约定文件（program.py brief 管道）。

## §5 验证总清单（阶段 5 断言源）

- V1 向量双吃：Go（T3/T5）与 Rust（T6）测试消费同一 `wire/vectors/*.json`，向量计数两侧一致
- V2 E4 回归：四自环例 EXIT=0 且断言逐字（G1；出处 U-M2-01 plan §4 T3 步 3）
- V3 conformance 全 PASS（**ECS 跑=验收权威**；本地跑同 PASS，但 FAIL 形态=握手过+IO 中断且复现时允许降级 fake-relay 并注明证据降级——learnings/2026-09-23-domestic-tls-interference-diagnosis 判别链，EG-10；首秒爬坡断言由 `--mib 8` 独立跑承载，EG-3）
- V4 计量：`relay_leg_bytes_total{dir="ingress"}` role 两序列**求和**差值 ∈ **[2,097,152, 2,100,000]**（egress 同口径同区间；逐序列断言假红——EG-8）——中继逐字节转发（R1-RA12），但 E2E 握手消息与密文 tag 属管道数据计入（R2-RB1），故有界非精确
- V5 `go test -race ./...`（server）与 `cargo test`（workspace）全绿
- V6 观测面无票据/payload：`grep -rn 'ticket=' server/ --include='*.go' --exclude='*_test.go' | grep -v ':[0-9]*:[[:space:]]*//' | wc -l` → **0**（**server 全域非测试码——R2-RC8 扩面**；第二段滤注释行且用 `[[:space:]]*`——Go 函数内注释是 tab 缩进，` *` 漏滤，N3 修；端点文档注释照抄 3.1 契约原文 `?ticket=<JWT>` 合法、不算泄漏面——EG-9；测试内构造查询 URL 合法不在约束面；m2relay-ticket 输出 `HOST_TICKET=` 为大写不匹配小写字面）；日志格式行 `sid=%.8s`（非 `sid=%s`，`grep -rn 'sid=%s' server/ --include='*.go'` → 0）；conformance 不打印 ticket（T7 代码审查锚）
- V7 tools/ 未收编（T6 cargo metadata 断言）
- V8 KI-017 继承声明在风险表（R8）

## §6 风险登记

| # | 风险 | 触发 | 半径 | 可逆 | 处置 |
|---|---|---|---|---|---|
| R1 | 停读背压 vs 保活判死冲突复现 | credit 尽/池满 | 误杀健康会话（U-M2-01 同族） | 可逆 | 首灌 ≤ 池容 + stall(15s) 先行 + 读循环只对违例者停读；T3 时序断言 |
| R2 | 信用死锁/空池饿死（池空但 credit 不再来的病态） | CREDIT 泵缺陷 | 会话假死 | 可逆 | 每 1s 授予节拍 + stall 兜底 + 客户端 45s 空闲看门狗重挂（T7） |
| R3 | Go↔Rust 契约漂移 | 两侧手写编解码 | 互操作断裂 | 可逆 | 向量双吃（V1）+ 契约单页单源 |
| R4 | tungstenite 语义意外（压缩/上限/取消） | T0 后仍有未知 | 自环/生产异常 | 可逆 | T0 证据表前置 + fake-relay 测试钉行为 |
| R5 | E2E 失败降级明文 | 握手异常 | 密文性破坏（NFR-4.4） | 不可逆级 | Handshake 错误硬失败不降级；T7 明文断言 |
| R6 | 爬坡参数不足防切流 | 真实家宽更严 | 传输被切 | 可逆 | env 可调 + 重挂语义兜底 + U-M2-07 标定 |
| R7 | relay 重启丢会话 | 容器重启/换镜像 | 活跃会话断 | 可逆 | 重启后 attach 得 4003，客户端回 U-M2-03 信令面重取票（C3 双端在线代价，已写 3.3） |
| R8 | sslip.io 域名/LE 限额（KI-017 继承） | 续期 429/第三方 DNS 故障 | TLS 失效 | 可逆 | 继承 KI-017 触发器；本单元不加面 |
| R9 | 反复被切耗尽 max_attach | 恶劣网络反复切断 | 会话彻底失败 | 可逆 | max_attach=16 出厂 + grace 内双腿重挂；U-M2-03 调 |

## §7 技能消费裁定节

（工序 4 litmus 彩排后预绑定——**默认消费**，dispatch 边界偏离须记 ledger Ruling。litmus：14 条执行级困惑全落修进正文（编号 litmus#1-14），总体判断「大概率一次走通」，最大风险=爬坡 t=0 起点未定义（已钉 RELAYED 时刻）+ T8⑤ 三层引号嵌套（已 base64 消解）。）

| 任务 | 预绑定组件（routing.yaml 名） | 用途 |
|---|---|---|
| T0 | （无——调研+工具链，routing 已排除 research） | — |
| T1 | contract-first | 契约矩阵+共享向量=双实现机器可校验权威 |
| T2 | golang-patterns; golang-testing | internal 包惯用结构；表驱动 ≥8+race |
| T4 | test-driven-development; golang-testing | 限速器先红后绿（fake clock）；7 具名用例 |
| T3 | test-driven-development; golang-patterns; golang-testing; latency-critical-systems | 状态机先红后绿；Hub/leg 并发+有界池；≥12 用例；停读背压 vs 保活时序 |
| T5 | golang-patterns; golang-testing; deployment-patterns | 装配+signal 优雅关；httptest/testutil；compose 透传 |
| T6 | contract-first; rust-testing | 逐向量断言双吃；json 断言+round-trip |
| T7 | hexagonal-architecture; rust-patterns; rust-testing; contract-first; error-handling | Transport trait=outbound port；tokio/async；fake relay 件+example；共享向量；TransportError 类型化 |
| T8 | deployment-patterns; systematic-debugging | docker/健康检查/回滚锚；FAIL 判别链归因 |
| T9 | （无——模板+既有实践提炼） | — |

审查面（分席消费，不属执行者）：code-review、security-review（routing stages=[review]）。

## §8 交接

引擎 = coding-forge（代码主导+git ✓）。隔离模式：默认 branch（`2026-09-24-u-m2-02-relay-prod`）。审查分席：实现/审查分席缺省（dispatch 派工，ZCode=platform-default）。
