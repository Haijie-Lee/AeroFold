# Wire 契约与中继传输语义（U-M2-02）

> 本文件为 U-M2-02 中继数据面 wire 契约唯一文档载体：附录 A（本文件当前全部）= T0 tungstenite 库语义实证表（工具链 + 钉版 + 六项语义）；正文契约矩阵/测试向量章节由 T1 追加（保留附录 A 原样）。
> [MODIFIED 2026-09-24]

## 附录 A　tungstenite 0.30.0 库语义实证表（U-M2-02 T0）

### A.1 工具链与版本表（T6/T7 回取，litmus#7）

| 项 | 值 |
|---|---|
| 工具链 | rustup stable（`winget install Rustlang.Rustup` v1.29.1，rustup-init.exe 自动装 stable toolchain）；默认 host `x86_64-pc-windows-msvc`（本机 VS2022 BuildTools + MSVC 14.44 在位，msvc host 可链接） |
| cargo | `cargo 1.98.1 (797e8a9bc 2026-08-05)` |
| rustc | `rustc 1.98.1 (48a229cea 2026-09-01)` |
| 安装日期 | 2026-09-24 |
| 网络 | crates.io 直连成功（`cargo fetch` 一次性通过），**未写 rsproxy 镜像**；`%USERPROFILE%\.cargo\config.toml` 未改动 |

Scratch crate：`$TEMP/wsprobe-pin`（`cargo new --lib`，不入仓，T6 版本核对复用）。`Cargo.toml` 逐字：

```toml
[package]
name = "wsprobe-pin"
version = "0.1.0"
edition = "2024"

[dependencies]
base64 = "0.23.1"
futures = "0.3.34"
snow = "0.10.0"
tokio-tungstenite = { version = "0.30.0", features = ["rustls-tls-webpki-roots"] }
```

四件钉版（执行时最新 stable，`cargo add` 自动解析 + `Cargo.lock` 核对）：

> [MODIFIED 2026-09-25] U-M2-05 T0：本附录 A.1 表追加三行 quinn/rcgen/ring（钉版出处 = docs/plans/2026-09-25-u-m2-05-quic-punch-plan.md §契约矩阵；解析实测 = `cargo build -p aerofold-transport-quic` + `Cargo.lock`，2026-09-25；R1 负向断言 `cargo tree | grep -c aws-lc-rs` = 0 通过）：

| 依赖 | 版本 | 用途（U-M2-02） |
|---|---|---|
| tokio-tungstenite | **0.30.0**（features=`["rustls-tls-webpki-roots"]`） | WS 客户端 + rustls 传输 |
| tungstenite（tokio-tungstenite 0.30.0 的底层协议 crate，同版本） | 0.30.0 | 协议语义层（本附录六项语义证据主体） |
| snow | **0.10.0** | Noise_XX E2E 握手（T7） |
| futures | **0.3.34** | StreamExt/SinkExt（split 读/写并发） |
| base64 | **0.23.1** | JWT payload base64url 解码（`URL_SAFE_NO_PAD` 引擎，litmus#5 同口径） |
| quinn | **0.11.12**（default-features=false，features=`["rustls","ring","runtime-tokio","log"]`） | QUIC 传输（U-M2-05 T0；ring provider 防 aws-lc-rs feature unification，R1；随行 quinn-proto 0.11.18 / quinn-udp 0.5.15） |
| rcgen | **0.13.2**（default-features=false，features=`["ring","pem"]`） | ephemeral 自签证书（U-M2-05 T0） |
| ring | **0.17.14**（default-features=false） | T1 直用 ring SHA-256 + rustls/quinn/rcgen 共同 provider（U-M2-05 T0） |

源码落点：`~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/<crate>-<version>/`（`cargo fetch` 已下载，litmus#3）。

### A.2 六项语义结论

#### ① 默认 max_message_size / max_frame_size 与配置点

- **结论**：`WebSocketConfig::default()` 默认 `max_message_size = Some(64 << 20)`（64 MiB）、`max_frame_size = Some(16 << 20)`（16 MiB），均为 `Option<usize>`（`None` = 不设限）。**源码出处**：`tungstenite-0.30.0/src/protocol/mod.rs:81-86`（字段）、`:99-105`（Default 实现）、`:127-136`（builder 方法 `max_message_size()`/`max_frame_size()`）。帧级上限在 `frame/mod.rs:161-199` `read_frame` 提前按帧长强制（`CapacityError::MessageTooLong`），消息级上限在 `protocol/mod.rs:686-707` 对完成消息（含分片聚合）强制。
- 配置点（tokio-tungstenite 传入路径）：`connect_async_with_config(request, config: Option<WebSocketConfig>, disable_nagle)`（`tokio-tungstenite-0.30.0/src/connect.rs:38-45`）、`client_async_with_config`（`lib.rs:90-119`）、`accept_async_with_config`（`lib.rs:137-151`）、`from_partially_read`/`from_raw_socket`（`lib.rs:218-244`）；`None` = 默认 64MiB。
- **对中继**：默认 64MiB ≫ Go 侧 `SetReadLimit(4MiB)`（plan §3.1），T7 必须显式 `WebSocketConfig::default().max_message_size(Some(4<<20))`（`max_frame_size` 默认 16MiB 已 ≥4MiB，可不改）。超限**不会自动关连接**（与 Go 返回错误后关 1009 不同），由调用方处置。

#### ② permessage-deflate 是否默认协商（feature 门控？）

- **结论**：tungstenite 0.30.0 **完全没有 permessage-deflate 支持**——无任何压缩 feature 门控（`Cargo.toml` `[features]` 仅 `__rustls-tls`/`default`/`handshake`/`native-tls`/`rustls-tls-*`/`url`），握手路径（client/server/handshake 模块）无 `Sec-WebSocket-Extensions` 协商代码，README 明示 “There is no support for permessage-deflate at the moment”。**源码出处**：`tungstenite-0.30.0/Cargo.toml:54-80`（features 块）、`tungstenite-0.30.0/README.md:75`、全源码 grep `deflate` 仅命中 `src/handshake/headers.rs:61,68`（header 解析测试，非协商实现）。
- **对中继**：默认即“不协商”，T7 “deflate 关” 无需任何配置；不存在 Go 侧“压缩零值禁用”的对照项，压缩永不发生（对 G5 帧长不变量零扰动）。

#### ③ close 握手语义与超时

- **结论**：`close()` 仅把 close 帧入队并 flush（tokio-tungstenite `close(msg)` = `SinkExt::send(Message::Close(msg))`），握手完成需用户持续调用 read/flush 驱动；**全链路（TCP connect → HTTP upgrade → close 握手）无任何内建超时**（grep 全部源码无 timeout）。状态机：`Active → ClosedByUs`（我方发起）→ 收对端回执 `CloseAcknowledged`；对端发起则 `Active → ClosedByPeer` 并**自动回 close 帧**（`do_close`）。client 角色须等 server 关底层 TCP 后才返回 `ConnectionClosed`（RFC 6455 服务器先关语义）；server 角色在双方 close 交换完成后由 `_write`/flush 关 TCP 并返回 `ConnectionClosed`。**源码出处**：`tungstenite-0.30.0/src/protocol/mod.rs:300-318`（close 文档）、`:337-338`（WebSocket::close）、`:597-608`（context close 实现）、`:716-753`（do_close 状态机）、`:795-824`（WebSocketState/can_read）、`:540-590`（_write server 终结）；`tokio-tungstenite-0.30.0/src/lib.rs:288-294`（close）、`:388-409`（Sink::poll_close）。
- **对中继**：Rust 客户端主动 close 时需自己驱动完成 + 自加超时（如 `tokio::time::timeout` 包读循环），与 Go 侧 coder/websocket “Close 内建 5s+5s 超时” 语义**不同**；收对端 close（如 4002/4003）时 `next()` 返回 `Message::Close(code)` 给用户，随后流终结。

#### ④ 读取消语义（drop future = ?）

- **结论**：**读是 cancel-safe（文档化承诺）**——`WebSocketStream` 文档明示：drop `next()` future（如 `tokio::select!` 另一分支先完成）不丢消息，下次 poll 从同一位置续读；内部缓冲与未完成分片状态（`WebSocketContext.incomplete`、`FrameCodec` 的 `in_buffer`）都持于 stream 本体而非 future。写侧（Sink）**无 cancel-safety 保证**。**源码出处**：`tokio-tungstenite-0.30.0/src/lib.rs:201-216`（`# Cancel safety` 文档块）；状态持有：`tungstenite-0.30.0/src/protocol/mod.rs:352-368`（WebSocketContext.incomplete）、`src/protocol/frame/mod.rs`（FrameCodec in_buffer）；底层读经 `compat.rs:149-165`（AllowStd::read，Pending→WouldBlock 由 `cvt` 转 Poll::Pending）。
- **对中继**：读循环可安全用于超时/select！模式；取消读不会造成帧错位，是中继“停读背压”可行性的前提（与 Go ctx 取消=硬拆 TCP 语义**不同**）。

#### ⑤ Write/Poll 并发语义

- **结论**：读（Stream）与写（Sink）可分别在**两个任务**并发使用（`split()` 官方模式）；内部 `WakerProxy` 双 waker 槽（read/write）保证读触发写（ping 自动 pong、close 回复）时两侧正确唤醒。但**同侧并发不受支持**：AsyncRead/AsyncWrite 各只能被单任务（单 waker）轮询，否则 waker 被覆盖致永久 Pending。写路径缓冲化：`write_buffer_size` 默认 128KiB，`write` 不保证即时落盘，`send` = write+flush；底层 WouldBlock 由 `cvt` 映射为 Sink `Poll::Pending`。`max_write_buffer_size` 默认 `usize::MAX`（无上限）——**WS 层默认无慢消费者背压保护**。**源码出处**：`tokio-tungstenite-0.30.0/src/compat.rs:19-46`（并发设计注释）、`:106-121`（WakerProxy）、`:149-192`（Read/Write impl）、`:194-203`（cvt）；`tokio-tungstenite-0.30.0/src/lib.rs:341-387`（Sink::poll_ready/start_send/poll_flush）；`tungstenite-0.30.0/src/protocol/mod.rs:265-267`（send）、`:491-530`（write/flush）、`:60-76`（write_buffer_size/max_write_buffer_size）。
- **对中继**：T7 transport-relay 用 `split()` 拆读/写两任务；慢消费者上界必须由 CREDIT 层承担（WS 层默认不封顶）；写侧 future 勿中途 drop。

#### ⑥ 与 coder/websocket v1.8.15 已实证表逐条对照（基准 learnings/2026-09-23-ws-relay-keepalive-death-judgment.md §3）

| Go coder/websocket 实证（学习文档 §3） | tungstenite 0.30.0 实证 | 对中继的影响 |
|---|---|---|
| 默认读上限 32768 B（SetReadLimit(n) 内部 +1B 余量），256KiB 帧被打死 | 默认 max_message_size 64MiB / max_frame_size 16MiB，**无 +1B 余量**，超限返回 `CapacityError` | 默认差异巨大；Rust 侧必须显式设 4MiB（§3.1）；超限不会自动关，需调用方关 |
| ctx 取消挂起 Reader/Writer = 硬拆整条 TCP（AfterFunc c.close()），close 交换无从发生 | 读取消 cancel-safe（drop future 不丢字节，lib.rs 文档化）；写无保证 | Rust 侧取消读是安全的，无需“置 closing→等在飞帧→Close→最后 cancel”编排；但取消语义不能代替 close 握手 |
| Close(code,reason) 无 ctx 形参、内建 5s+5s 超时（close.go:88） | close() 仅入队 close 帧；握手完成靠后续 read/flush 驱动；**无任何内建超时** | Rust 侧 close 必须自驱动 + 自加超时（否则对端不回执则永久挂起） |
| Ping(ctx) 同步阻塞等 pong；pong 仅读循环消费（禁读泵内联 ping） | 无同步 ping API；收到 ping 自动入队 pong，由下一次 read/write/flush 发出（read 循环内自动 flush） | Rust 侧 keepalive ping 需在写任务自实现，pong 回复由读循环自动驱动（与 Go 同族：勿在阻塞读中内联 ping） |
| 压缩零值即禁用（CompressionDisabled=iota 首值，nil 选项=不协商） | **压缩完全不存在**（无 feature、无协商代码、README 明示） | “deflate 关”恒成立，无需任何配置；比 Go 侧更彻底 |

- **结论**：六项对照无“语义反转”项，最大差异集中在 ① 默认上限（64MiB vs 32KiB）与 ③ close 超时（无内建 vs 5s+5s）；②④⑤ 对中继均更有利（零压缩、读取消安全、双任务并发官方支持）。**源码出处**：对照基准 = `docs/learnings/2026-09-23-ws-relay-keepalive-death-judgment.md:20-27`；Rust 侧证据 = 本表 ①②③④⑤ 行。

### A.3 探针记录与疑点处置

- 六项结论全部由源码直接实证（`~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/` 下 0.30.0 三 crate 实读 + grep），无遗留疑点，**未跑最小探针**；最关键的 ④（读取消）由 `tokio-tungstenite/src/lib.rs:201-216` 的 `# Cancel safety` 文档块直接承诺。
- Scratch crate `$TEMP/wsprobe-pin` 保留不删（T6 版本核对/litmus#8 回取钉版）。
- 网络现实：crates.io 直连可用（`cargo fetch` 一步成功），未启用 rsproxy-sparse 镜像。

---

## 契约矩阵正文（U-M2-02 T1 追加；唯一真源 = docs/plans/2026-09-24-u-m2-02-relay-prod-plan.md §3.1–§3.10）

> 标注约定：每行附 **Go 实现点 / Rust 实现点 / 向量标识**；向量标识 = `wire/vectors/*.json` 中 `name` 字段值（litmus#14），无共享向量的行记「无」。向量双吃（V1）：Go（T3/T5）与 Rust（T6）测试消费同一 `wire/vectors/*.json`。

### C.1 端点与连接（§3.1）

| 项 | 契约值（誊录） | Go 实现点 | Rust 实现点 | 向量标识 |
|---|---|---|---|---|
| 配对端点 | `GET /m2relay/pair?ticket=<JWT>[&hint_mbps=<1..1000>]`（WS 升级；hint 缺省=不 clamp；越界 clamp 到界内） | T5 main.go 路由注册 + T3 Hub.Attach（hint clamp [1,1000] 存而不用，经 §3.10 rate_hint 交 U-M2-03） | T7 transport-relay connect（wss；`resolve` 可钉 IP 直拨） | 无 |
| 既有健康端点 | `/m2relay/healthz` 原样保留（不产 conn 日志） | T5 main.go 既有（不动） | 不涉及（服务器端点） | 无 |
| E4 端点 | `/m2relay/{source,sink,echo}`：`M2RELAY_E4_PATHS=true` 且 token 非空才注册，行为逐字同 U-M2-01；否则 404 | T5 main.go 门控注册（G1：E4 路径永不整形） | 不涉及（服务器端点） | 无 |
| WS 消息上限 | /pair 腿单消息 ≤4MiB：relay `SetReadLimit(4MiB)`；Rust 侧 tungstenite `max_message_size` 同值（T0 附录 A① 表定配置点） | T3 leg 读泵 `SetReadLimit(4<<20)` | T7 `WebSocketConfig.max_message_size(4<<20)`（附录 A①：超限不自动关，调用方处置） | 无 |
| TLS | Caddy 终结（沿用，Caddyfile 不改——/pair 已被 `/m2relay*` 覆盖）；metrics 不经 Caddy | T5 compose.yaml（Caddyfile 不改） | T7 tokio-tungstenite + rustls（webpki-roots） | 无 |

### C.2 Ticket claims（§3.2；JWT HS256；`server/internal/relayticket` 唯一定义点）

claims 全集（逐字）：

```json
{ "v":1, "sid":"<32 hex>", "role":"host"|"guest", "fp":"<≤64 字节不透明指纹>",
  "iat":<unix>, "exp":<unix>, "jti":"<随机>", "max_attach":<int> }
```

| 项 | 契约值（誊录） | Go 实现点 | Rust 实现点 | 向量标识 |
|---|---|---|---|---|
| Verify 范围 | **只做前四步**：alg==HS256 → 签名 → exp → sid/role 形态；第 5 步（该 sid attach 次数 < max_attach）是有状态检查，**由 Hub 承担**（失败→4005） | T2 `relayticket.Verify`（前四步）+ T3 Hub（第 5 步→4005） | 不验签（见下行 sid 提取） | 无（claims 形态边界测试在 T2 表驱动 ≥8 用例） |
| 客户端 sid 来源 | base64url（**unpadded、URL-safe——JWT 标准编码，标准 base64 引擎解码必失败，litmus#5**）解 JWT payload（不验签，仅用于 E2E prologue——R1-RA13） | 无（中继不解析客户端 payload） | T7 base64 `URL_SAFE_NO_PAD` 引擎解 payload 取 sid | 无 |
| dev CLI | `server/cmd/m2relay-ticket`：**缺省铸一对**（同 sid host+guest 两张，stdout 两行 `HOST_TICKET=...`/`GUEST_TICKET=...`）；`-role host`/`-role guest` 单行；`-sid <hex|auto>`、`-ttl 3600`、`-max-attach 16`；key 读 env | T2 cmd/m2relay-ticket | 无（测试票据经 CLI 产出入 env） | 无 |

### C.3 会话生命周期（§3.3）

状态机（逐字）：

```
host attach ──→ 创建会话 → WAIT_PEER(≤ M2RELAY_WAIT_PEER_S，超时→host 关 4006，会话 GC)
             ──guest attach──→ RELAYED（双向管道+CREDIT 起灌+shaper 生效+客户端此时开始 E2E 握手）
guest attach 查表落空 ──→ 停靠配对窗口（M2RELAY_GUEST_PAIR_WAIT，默认 2s）等 host 同 sid 建会信号；过窗仍无会话 ──→ 关 4003 [MODIFIED 2026-09-24——真并发双腿 join! 下 guest-first 查表竞态，P0 cdc0dcf]
同 role 对非 TOMBSTONE 会话重复 attach ──→ 关 4005（R2-RB12）
任一腿【非正常】断（网络断/保活判死/协议关）──→ 对端关 4002 PEER_GONE；会话进 TOMBSTONE(M2RELAY_RESUME_GRACE_S)
             ──双腿在 grace 内各凭原票 re-attach（计 max_attach）──→ 重新 RELAYED（新 E2E 握手）
任一腿【干净】关（WS close 1000/1001）──→ 对端也以 1000 关（metrics reason=clean_peer），会话**即刻 GC 不进 TOMBSTONE**（R2-RB8）
grace 超时 / max_attach 耗尽 ──→ 会话 GC
relay 进程重启 ──→ 内存表清空，全部 attach 得 4003（客户端回 U-M2-03 信令面重取票，C3 代价）
```

| 项 | 契约值（誊录） | Go 实现点 | Rust 实现点 | 向量标识 |
|---|---|---|---|---|
| attach 语义 | 一条 WS 腿 = 一次 attach | T3 Hub.Attach | T7 connect | 无 |
| 活跃会话 gauge | `relay_sessions_active` 只计 WAIT_PEER+RELAYED 两态（R2-RB8） | T3/T5 | 不涉及 | 无 |
| 客户侧重挂 | grace 内双腿各凭原票 re-attach（计 max_attach）；重启后 attach 得 4003 | T3 Hub.Reattach | T7 `reattach()` 助手 + 内置 45s 空闲看门狗（R1-RA16；「数据」只计 >8B 非 CREDIT 消息，R2-RB13） | 无 |

### C.4 CREDIT 帧（§3.4；v1 冻结；唯一带内消息；方向仅 relay→client）

| 项 | 契约值（誊录） | Go 实现点 | Rust 实现点 | 向量标识 |
|---|---|---|---|---|
| 帧格式 | WS BINARY 恰 8 字节：`[0x01][credit:u56 big-endian]`（credit = 本次**新增**可发送字节数，非累计） | T3 读泵识别 8B 帧 + 授予泵组帧 | T6 `CREDIT_FRAME_LEN=8`/`decode_credit`/`encode_credit` | credit-v1-zero、credit-wrong-version、credit-truncated-7b（格式判别面） |
| 溢出 | 客户端累计发送超累计授予 → 中继关 **4000 CREDIT_OVERFLOW** | T3 记账→4000 | T7 发送前检查窗口、本地先拒防溢出 | 无 |
| 首灌 | attach RELAYED 时双腿各首灌 **min(BURST, POOL_CAP)**（默认 min(4MiB,2MiB)=2MiB，恒 ≤ 池容——R1-RA4） | T3 Hub 进 RELAYED 起灌 | T7 连接后收到首 CREDIT 帧 | credit-initial-2mib（R2-RB3） |
| 周期授予 | 此后每 1s 授予 **对端腿 shaper 的 rate(t)×1s**（下限 0；**不消耗 shaper 桶 token**——桶 token 只被「向该腿的写泵」消耗，R1-RA5）；每腿一个 Shaper 实例 | T3 `Hub.GrantTick()`（T5 只挂 1s ticker 调用——litmus#6） | T7 收 CREDIT 帧即 +（8B CREDIT 帧不重置看门狗，R2-RB13） | credit-burst-4096kb、credit-u56-max（编码域） |
| 计量 | `relay_leg_bytes_total` 只计**数据字节**，CREDIT 帧不计（R1-RA12）；**E2E 握手消息与密文 tag 属管道数据，计入**（R2-RB1——计量断言为有界区间，V4） | T3 计数/T5 暴露 | T7 ConnStats 同口径（只计数据消息字节） | 无 |

向量文件 `wire/vectors/credit.json`（schema `{"name","hex","expect":"accept|reject","note"}`）：4096KB 编码 hex `0100000000400000`；首灌 2MiB 编码 hex `0100000000200000`（R2-RB3）。

### C.5 WS close code 注册表（§3.5；relay→client；向量 `wire/vectors/closecodes.json`，hex=u16 大端 2 字节）

| code | 名 | 语义（誊录） | Go 实现点 | Rust 实现点 | 向量标识(hex) |
|---|---|---|---|---|---|
| 4000 | CREDIT_OVERFLOW | 客户端超信用发送 | T3 close code 常量 | T6 `CloseCode` 枚举 + u16 互转 + `hex()` | CREDIT_OVERFLOW(`0fa0`) |
| 4001 | SLOW_CONSUMER | 会话池滞留且 ≥M2RELAY_STALL_S 零排空（双腿同关） | T3 stall 探测（**恒先于保活判死**） | 同上 | SLOW_CONSUMER(`0fa1`) |
| 4002 | PEER_GONE | 对端腿断（含对端被 CGNAT 切） | T3 腿断广播 | 同上（映射 `TransportError::Closed`） | PEER_GONE(`0fa2`) |
| 4003 | SESSION_EXPIRED | ticket exp 到期 / sid 未知或已 GC / 进程重启后重挂 | T3 Attach 检查 | 同上 | SESSION_EXPIRED(`0fa3`) |
| 4004 | TICKET_INVALID | 验签/claims 失败 | T2 Verify 失败→T3 关 | 同上 | TICKET_INVALID(`0fa4`) |
| 4005 | SLOT_CONFLICT | max_attach 耗尽（Hub 检查，见 C.2） | T3 attach 计数检查 | 同上 | SLOT_CONFLICT(`0fa5`) |
| 4006 | WAIT_PEER_TIMEOUT | host 等待对端超时 | T3 wait-peer 定时器 | 同上 | WAIT_PEER_TIMEOUT(`0fa6`) |
| 4007 | SERVER_SHUTDOWN | 优雅停机 | T5 SIGTERM/INT 向全部在途腿广播（EG-6：非死注册） | 同上 | SERVER_SHUTDOWN(`0fa7`) |
| 4008 | KEEPALIVE_TIMEOUT | 腿保活判死（入站断流 ≥30s；R2-RB14） | T3 保活判死关 4008 | 同上 | KEEPALIVE_TIMEOUT(`0fa8`) |

client→relay 仅允许 1000/1001。**stall(15s) 恒先于保活判死(30s) 触发**——停读-保活冲突的时序解（R1）。

### C.6 shaper（§3.6；写侧令牌桶，爬坡；**只绑 /pair 会话腿，每腿一个实例；E4 路径永不整形**）

| 项 | 契约值（誊录） | Go 实现点 | Rust 实现点 | 向量标识 |
|---|---|---|---|---|
| 速率公式 | 速率(t) = min(MAX, R0 + RAMP×t) | T4 `Shaper{R0,Ramp,Burst,Max}`（字节域）+ `Take(n, now)`/`Wait(ctx, n)` | T7 fake relay 按 §3.6 复刻整形注入（爬坡用例，测试数据每腿 ≥4MiB） | 无 |
| 令牌桶 | **桶容量 = BURST（4096KB）；初始水位 = R0 首秒额度（R0/8 = 750,000 字节），非满水位**；此后按速率(t) 注入、桶容量封顶。首秒总放行 ≈ 750,000 + 812,500 ≈ **1.56MB ≪ 9MB 切流线**（U-M2-01 实测 2026-09-24；R1-RA18）。BURST 只限制停顿后一次可补的量（抖动恢复） | T4 fake clock 断言：t=0 Take(4MB) ≤1_600_000、t=1.2s 累计 ≤1_740_000 | T7 首秒爬坡断言：每腿**接收** 0–1s ≤1_600_000（t=0=attach 进 RELAYED 时刻；仅 `--mib ≥8` 非空洞；发送方向不设此断言） | 无（数值界断言，非 JSON 向量） |
| 参数 | R0=M2RELAY_SHAPER_R0_MBPS=6、RAMP=M2RELAY_SHAPER_RAMP_KBPS_PER_S=1000（**KBPS=千比特：1000 kbps/s = 125,000 B/s²——勿读成千字节（litmus#4）**）、MAX=M2RELAY_SHAPER_MAX_MBPS=0(不设限)、`M2RELAY_SHAPER_ENABLED` 默认 true；手写实现（G2，不引 x/time） | T4/T5 | 不涉及 | 无 |

### C.7 env 总表（§3.7）

`M2RELAY_ADDR`(:8084)、`M2RELAY_TOKEN`(E4 门控)、`M2RELAY_E4_PATHS`(false)、`M2RELAY_TICKET_KEY`(空→/pair 503 文本 `ticket key not configured`)、`M2RELAY_SHAPER_ENABLED`(true)、`M2RELAY_SHAPER_R0_MBPS`(6)、`M2RELAY_SHAPER_BURST_KB`(4096)、`M2RELAY_SHAPER_RAMP_KBPS_PER_S`(1000)、`M2RELAY_SHAPER_MAX_MBPS`(0)、`M2RELAY_POOL_CAP_KB`(2048)、`M2RELAY_STALL_S`(15)、`M2RELAY_WAIT_PEER_S`(120)、`M2RELAY_RESUME_GRACE_S`(60)、`M2RELAY_GUEST_PAIR_WAIT`(2)[MODIFIED 2026-09-24]、`M2RELAY_METRICS_ADDR`(127.0.0.1:9094，空=禁；**容器态 compose 覆盖为 0.0.0.0:9094**——容器内绑 lo 端口映射不可达，R1-RA9/B7)。

| Go 实现点 | Rust 实现点 | 向量标识 |
|---|---|---|
| T5 main.go 装配（G9：全参数 env 可调、默认值出厂）+ compose.yaml 透传 | 无（客户端不读中继 env；仅 ConnectOpts.url/ticket/hint_mbps） | 无 |

### C.8 指标（§3.8；Prometheus；禁 session_id 标签；字节计数只含数据帧，CREDIT 不计）

`relay_sessions_active`(gauge，只计 WAIT_PEER+RELAYED)、`relay_sessions_created_total`、`relay_session_close_total{reason}`(reason∈C.5 名+`normal`+`clean_peer`)、`relay_leg_bytes_total{role,dir}`(dir∈ingress|egress；**{host,guest}×{ingress,egress} 四组合启动时预初始化为 0**——带标签 counter 首观测前无序列，R2-RB7)、`relay_shaper_wait_seconds_total`、`relay_credit_overflow_total`。

| Go 实现点 | Rust 实现点 | 向量标识 |
|---|---|---|
| T5 metrics handler（独立 mux 监听 METRICS_ADDR；`prometheus/testutil` 验证；metrics 不经 Caddy） | T7 `ConnStats{bytes_in,bytes_out}`（客户端侧统计，非 Prometheus 面） | 无 |

### C.9 Rust 侧类型与 E2E（§3.9；阶段 4 消费面）

| 项 | 契约值（誊录） | Go 实现点 | Rust 实现点 | 向量标识 |
|---|---|---|---|---|
| workspace 布局 | 根 `Cargo.toml` workspace：`crates/aerofold-transport`、`crates/aerofold-transport-relay`（tokio-tungstenite + rustls 实现：credit 记账、snow Noise_XX、重挂助手、`conformance` example）、`crates/aerofold-wire`（CREDIT 编解码 + close code 表，**测试消费 `../../wire/vectors/*.json`**） | 无 | T6/T7 | aerofold-wire 消费 C.4/C.5 全部向量（向量计数两侧一致，V1） |
| Transport 契约 | `trait Transport { async fn connect(opts: ConnectOpts) -> Result<Box<dyn TransportConn>, TransportError> }` 工厂面、`trait TransportConn: AsyncRead + AsyncWrite { fn stats(&self) -> ConnStats }`、`ConnectOpts{url, ticket, hint_mbps: Option<u16>, resolve: Option<IpAddr>}`、`TransportError{Upgrade|Handshake|Credit|Closed(CloseCode)|Io|Timeout}`、`ConnStats{bytes_in: u64, bytes_out: u64}`——R1-RA21。契约 = 「机密、认证的字节流」（AsyncRead+AsyncWrite），QUIC 未来实现同契约 | 无（中继零解析 DATA 帧，G3） | T6/T7 | 无 |
| 客户端 sid 来源 | base64url（unpadded）解 JWT payload 取 sid（不验签，R1-RA13；litmus#5 同口径） | 无 | T7 | 无 |
| **Noise_XX 角色契约** | **initiator=host、responder=guest（由 ticket role claim 推导）——跨端握手参数唯一真源在本行（exit-gate EG-4 补），T7 按此实现** | **端到端仅客户端实现，中继零解析无 Go 实现点** | T7 snow Noise_XX，role 由 ticket claims 推导 | 无 |
| **prologue** | **prologue 的 sid_bytes = sid 32 字符 hex 的 ASCII 原文（不做 hex 解码为 16 字节——litmus#12 钉形）**；T7 组装口径 = `b"aerofold-relay-v1" + sid 的 32 字符 hex ASCII 原文`，握手超时 10s，失败 = `TransportError::Handshake` **硬失败不降级明文**（R5） | 无（同上） | T7 | 无 |

### C.10 交接面（§3.10；喂 U-M2-03）

`SessionOffer` 字段清单：sid、host_ticket、guest_ticket、E2E keying 引用（预留）、rate_hint。U-M2-03 = 唯一 minter；本单元 verify-only + dev CLI。

> [MODIFIED 2026-09-24] U-M2-03 minter 产出物 = **票对**（同 sid host+guest 双票）；投递载荷 = **单角色裁剪**（最小授权——载荷只含本角色 role/ticket，信令面出站形态冻结于 C.12 `connect.session_offer`）。sid = hex(HMAC-SHA256(key, "sid:"+session_id) 前 16 字节)（32 小写 hex）；mint 时服务端日志一行 session_id↔sid 映射（`sid=%.8s` 口径，无票值）。**relay_urls/stun_servers 唯一来源 = env `AEROFOLD_PUBLIC_ORIGIN`**（Host 头兜底废除——现实入口 :8080 明文直发，Host 头必产坏值）。

| Go 实现点 | Rust 实现点 | 向量标识 |
|---|---|---|
| T5 /pair（hint clamp 值经 rate_hint 交 U-M2-03 下发；策略学习归 U-M2-06） | 无（U-M2-03 消费面） | 无 |

### C.11 帧区分不变量（G5，单列）

- **relay→client 方向，恰 8 字节的消息 ⇔ CREDIT；数据消息恒 ≥16 字节**（中继切块规划保证每块 ≥16B；尾块 <16B 滞留与后续字节合并）。
- **唯一例外 = 流结束（对端关/EOF）时的残余尾块原样 flush**——此时对端读循环已退出，无误判窗口。
- 尾块 flush 先于对端 close 帧；机制=close 帧由该腿写泵末位代发（同 goroutine 结构保序）[MODIFIED 2026-09-24]。
- client→relay 方向无此约束（中继全读为数据）。
- Go 实现点：T3 leg 写泵（切块规划 ≥16B / 尾块滞留合并 / 流结束 flush 例外——R2-RB10 两边界用例）。
- Rust 实现点：T7 发送块 64KiB 定长、尾块不足原样发（客户端消息 ≥16B 恒成立——G5 客户端侧；尾 flush 例外属流结束侧）；空闲看门狗「数据」只计 >8B 非 CREDIT 消息（R2-RB13）。
- 向量标识：credit-v1-zero（8B 判别正值基线）、credit-truncated-7b（非 8B 长度判别拒绝面）、credit-wrong-version（版本字节判别拒绝面）。

### C.12 信令面消息注册表与 STUN 观测口径（U-M2-03 T0 追加；唯一真源 = docs/plans/2026-09-24-u-m2-03-rendezvous-plan.md §3.2/§3.3/§3.5）

#### 入站注册表（client→server，WS 信封 `{"type":...,"payload":...}`）

| type | payload 形态 | 处理语义 | 限流 | 错误面 |
|---|---|---|---|---|
| `connect.candidates` | `{"session_id":"<uuid>","candidates":[...],"ipv6_enabled"?}`——**WS 专用外层结构 `wsCandidatesRequest`**（`SessionID string json:"session_id"` + 内嵌既有 `candidatesReportRequest` 的 Candidates/IPv6Enabled 字段）；注意既有 REST body `candidatesReportRequest` 不含 session_id（REST 会话 id 来自 URL param），两形态并存 | 与 REST `POST /api/v1/sessions/{id}/candidates` **完全一致**（同一核心函数单源：24 上限、type+ip+port 去重、AC-26 幽灵过滤、状态机门槛（门槛四态 accepted/connecting/transferring/paused，S1 2026-10-01 扩，原 accepted/connecting）、对端推送） | 每连接手写令牌桶，默认 **20 msg/s，桶容量 = 速率**（`AEROFOLD_WS_INBOUND_RATE`；连发第 21 条触发 slow） | 坏帧（解析失败/校验失败/状态门槛拒绝）**静默 warn + 计数不断链**，不回错误帧 [MODIFIED 2026-10-01] |
| `device.online` | 既有内联语义 | 保留原样（G1 零回归） | 同桶 | 同上 |
| （未注册 type） | 任意 | **忽略不断链**（ws.go §0 既有契约，零回归） | 不入桶（注册闸先于限流） | 静默计数，type label 记字面 `unknown`（不取原始字符串，防 label 基数爆炸） |

#### 出站注册表（server→client）

| type | 时机 | 消费方 |
|---|---|---|
| `connect.session_offer` | accept 成功后各推当事方一份（插入点 = `pair.accepted` 发出后；`M2RELAY_TICKET_KEY` 未配则跳过）；REST `GET /api/v1/sessions/{id}/relay-offer` 兜底拉取同形 | 当事双方（载荷各含本角色票，见下行角色裁剪） |

`connect.session_offer` 载荷（八字段，逐字；出站事件与 REST 响应同形；金样 = `wire/vectors/session_offer.json`）：

```json
{"session_id":"<uuid>","sid":"<32hex>","role":"host|guest","ticket":"<JWT>","relay_urls":["wss://<host>/m2relay/pair"],"stun_servers":["<host>:3478","<host>:3479"],"expires_at":"<RFC3339>","rate_hint":0}
```

- `sid = hex(HMAC-SHA256(key, "sid:"+session_id) 前 16 字节)`（32 小写 hex）；`fp = hex(HMAC(key,"fp:"+session_id) 前 16 字节)`（只入票，不出现在本载荷）。
- **角色裁剪（最小授权）**：minter 产出物 = 票对，投递载荷只含本角色 role/ticket。
- **RoleMapping 冻结（单点常量 `relayoffer.RoleMapping`）**：`{"sender":"host","receiver":"guest"}`。
- `relay_urls`/`stun_servers` **唯一来源 = `AEROFOLD_PUBLIC_ORIGIN`**（构造期注入；未配置 → 两数组为空，客户端回退已知配置；无 Host 头兜底，见 C.10 注记）。`rate_hint` 契约四钉（U-M2-06）：**单位 Mbps**（十进制兆比特每秒）；**0=无建议**（客户端自决，忽略合法）；**非绑定**（服务端策略建议，非准入/限速依据）；**与 `/m2relay/pair` `hint_mbps` 同域 [1,1000]**。默认关/unlimited → 恒 0；金样 note 同步 = `wire/vectors/session_offer.json`。
- **覆盖面注记（U-M2-06 残余口径；2026-09-26 U-M2-08 T7 收口）**：配额闸与 rate_hint 策略执行点 = server REST `GET /api/v1/sessions/{id}/relay-offer`（429 `QUOTA_EXCEEDED`）与 relay-usage 上报/查询端点（contract-v1 §3.6）；**WS 自动推送面（`connect.session_offer`）的 rate_hint 已填充（与 GET 面同源同短路）；配额不前置执法——执法点维持三处（pair accept / relay-offer GET / relay-usage 记账），D-15 裁定**（详见 relay-limits.md）。

> [MODIFIED 2026-09-25] U-M2-06（rate_hint 填充与配额闸契约化；唯一真源 = docs/plans/2026-09-25-u-m2-06-limits-metering-plan.md 契约矩阵）：上行 `rate_hint` 四钉措辞取代旧「恒 0（U-M2-06 填充）」占位注记；载荷八字段与金样逐字不变（`"rate_hint": 0` 默认关自洽）；架构双闸/覆盖面/env 全景 = `docs/architecture/relay-limits.md`。

#### STUN 观测口径（server UDP 面）

- **端口**：3478/3479 双端口（`AEROFOLD_STUN_PORTS`），观测目的 = **mapping 维**（同一源对不同目标端口，NAT 出口映射是否变化）。
- **回包口径**：Binding Response（类型 0x0101）+ **XOR-MAPPED-ADDRESS（类型 0x0020）**单属性；X-Port = 端口 ⊕ cookie 高 16 位（0x2112）、X-Address(IPv4) = IP ⊕ cookie（0x2112A442）；事务 ID 原样回带；非 Binding 请求/畸形包**静默丢**（防放大：只回源）。
- **filtering 维出清声明**：本部署单公网 IP，filtering 行为（地址/端口依赖过滤）无法从单 IP 出清判定——**U-M2-04 只吃 mapping 维 lite 口径**；filtering 维与双公网 IP 观测挂起（触发器 = U-M2-04 双端口不够定案）。
- 限流：per-源 IP 令牌桶 `AEROFOLD_STUN_RATE`(10)/`AEROFOLD_STUN_BURST`(30)，超限静默丢并计数；金样向量 = `wire/vectors/stun_binding.json`（respond 两条的 response_hex 已 XOR 编码自证，消费侧逐条解码断言）。

> [MODIFIED 2026-09-25] U-M2-04 CHANGE-PORT-lite 口径（RFC 5780 §7.2：CHANGE-REQUEST=0x0003，change-IP=0x04、change-port=0x02；唯一真源 = docs/plans/2026-09-25-u-m2-04-nat-classify-plan.md §3.1）：filtering 维由上方「单 IP 无法出清」修订为**可判 non_port_dependent vs port_dependent**（对主口发 CHANGE-PORT 请求：得兄弟口回包→non_port_dependent；同口回落/超时→不支持 discovery 或 port_dependent，判定序见 plan §3.1）——EIF/ADF 与 ADM/ADPM 全分型不可分**挂起维持**；mapping 维补：端口稳定 = 非端口依赖映射（EIM|ADM，跨地址不可分），端口变化 = ADPM。金样向量注册 = `wire/vectors/nat_discovery.json`（六键 schema 沿用 stun_binding.json + respond 条可选 `alt_response`；Go-only，Rust wire 不消费）。安全不变量注记：alt 回包仍**只回源地址**（仅经兄弟 socket 改变源端口，防反射放大不变）；per-源 IP 令牌桶限流先于解析，对 CHANGE-REQUEST 扩展报文同样生效、不豁免。

