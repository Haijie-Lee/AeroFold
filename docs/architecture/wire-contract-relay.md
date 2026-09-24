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

| 依赖 | 版本 | 用途（U-M2-02） |
|---|---|---|
| tokio-tungstenite | **0.30.0**（features=`["rustls-tls-webpki-roots"]`） | WS 客户端 + rustls 传输 |
| tungstenite（tokio-tungstenite 0.30.0 的底层协议 crate，同版本） | 0.30.0 | 协议语义层（本附录六项语义证据主体） |
| snow | **0.10.0** | Noise_XX E2E 握手（T7） |
| futures | **0.3.34** | StreamExt/SinkExt（split 读/写并发） |
| base64 | **0.23.1** | JWT payload base64url 解码（`URL_SAFE_NO_PAD` 引擎，litmus#5 同口径） |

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
