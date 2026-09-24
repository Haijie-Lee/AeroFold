# AeroFold 工程约定（CONVENTIONS.md）

> 每条约定合法性三选一：生态标准（注明出处）/ 裁定（ADR/plan 条目编号）/ 现有代码（文件:行）。全文 ≤30 行硬顶——brief 注入上限 25 行，超线被截断。

## 语言

- Go 1.27（server/go.mod）+ Rust workspace（members=crates/*，resolver=2）；三方依赖唯一钉版口 = 根 Cargo.toml `[workspace.dependencies]`，crate 侧 `workspace = true` 引用，禁旁路直写（Cargo.toml:9-21）。
- 零新增 Go 依赖（G2）：标准库可手写即不引库——shaper 手写令牌桶不引 x/time（server/internal/relay/shaper.go:29）；钉版出处 = docs/architecture/wire-contract-relay.md 附录 A.1。
- Rust 异步运行时 = tokio；tokio-tungstenite 钉 0.30.0，same-minor 不漂（Cargo.toml:13-14）。

## 错误处理

- Go：包级 sentinel error + `errors.Is` 判别，禁字符串匹配错误文本；错误→协议码映射集中在定义处注释（relayticket.ErrExpired→4003 / ErrInvalid→4004，server/internal/relayticket/relayticket.go:27-32）。
- Rust：类型化错误枚举（WireError/TransportError），`Closed` 载荷 = CloseCode 而非裸 u16（crates/aerofold-transport/src/lib.rs:32）；E2E 握手失败硬失败，禁降级明文。
- 协议错误字面值单一权威 = §3.5 注册表 + wire/vectors/closecodes.json，双实现禁造表外值（server/internal/relay/hub.go:25；docs/architecture/wire-contract-relay.md:156）。

## 日志

- 结构化日志 = slog JSON → stdout（server/internal/obs/logging.go:12-15）。
- 票据与 payload 不入日志/指标/git（G4）；连接日志只记 sid 前 8 hex + role + close code 名，格式行固定 `sid=%.8s` 非 `sid=%s`（server/cmd/m2relay/main.go handlePair conn 日志行；server/internal/relay/hub.go attachLocked reject / teardown closed 日志行）。

## 测试纪律

- Go：表驱动测试 + 用例具名（server/internal/relayticket/relayticket_test.go:104）；`go test -race ./...` 全绿是门槛（G7）。
- 契约变更 = 向量双吃：Go 与 Rust 测试同吃 wire/vectors/*.json，改向量必两侧同步，否则一侧红（server/internal/relay/hub_test.go:966；crates/aerofold-wire/src/lib.rs:162）。
- 验收链：本地自环 → ECS 实测（权威）→ 服务端 metrics 真值断言（如 relay_leg_bytes_total 有界区间），禁只凭客户端单方输出下结论（plan §4 T8）。
- 每任务恰一个 commit，显式路径暂存，禁 `git add -A`（G8）。
