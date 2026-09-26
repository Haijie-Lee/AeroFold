# U-C-03 复盘：跨 workspace path 依赖接线 / trait 对象进 Unpin 泛型 / WS 鉴权帧双形态

> 来源：U-C-03 发送链真实接线批（2026-09-26，分支 2026-09-26-u-c-03-sender-realwiring，
> commit 613b4ce/5723376/9793fc6/8e0fb2d 可复核）。三条可复用教训均有实证出处
> （progress 台账 .campaign/evidence/client/c03-sender-realwiring.md 与各 commit）。

## 何时需要

- 给 Tauri 壳（独立 workspace）接根 workspace crates 的 path 依赖时；
- 把 trait 对象（`Box<dyn Trait>`）传进 `S: AsyncRead + AsyncWrite + Unpin` 型泛型
  API 碰 E0277 时；设计「要被泛型约束面消费」的 transport trait 时；
- 同仓双形态（真服务端 + client-mock）项目里写 WS 鉴权帧构造代码前。

## 一、跨 workspace path dep 的 workspace=true 继承解析成立（T0 实证）

client/src-tauri 是独立 workspace（空 members 表即脱离根 workspace，Cargo.toml:1-2）。
T0 以 path 依赖接入发送链四件 crates（aerofold-transport / -relay / -send / -wire，
Cargo.toml:32-38，commit 613b4ce），crates 侧的 `dep.workspace = true` 继承字段由
**根 workspace**（根 Cargo.toml 的 workspace.dependencies）解析——src-tauri 自己无需
持有版本表，path 依赖照样吃到继承。

- 实证：临时外部 workspace `cargo metadata` exit 0 旁证 + src-tauri `cargo check`
  全绿（1m38s，Cargo.lock +263 行即继承链全展开的物证）。
- 前提纪律（两条缺一不可）：①**path 依赖行禁写 version/features 字段**（禁版本
  双源，Cargo.toml:32 注释原文）；②两侧同名 dep 的版本/feature 人工核对一致后再
  接线——继承解析成立不等于两侧声明自动兼容。

## 二、`Box<dyn TransportConn>` 传不进 Unpin 泛型——具体类型出口是正解（E0277 实编译证）

`Box<dyn TransportConn>` 无 `Unpin`（trait 对象本身 `!Unpin`，Box 装箱也不补），
传不进 `S: AsyncRead + AsyncWrite + Unpin` 的泛型约束面——E0277 实编译证，非猜测。
给 trait 对象手动 `impl Unpin` 是错误方向（对未知 Self 做 Unpin 承诺是 unsafe 谎言面）。

- 解法：relay 库提供返回**具体类型**的 API `connect_with_params → RelayConn`
  （send_engine.rs:24/:425），泛型约束在具体类型上自然满足；trait 对象只留给真正
  需要类型擦除的存储面。
- 纪律（trait 设计层普适）：**需要被泛型 API 消费的连接面，除 trait 对象外必须
  暴露具名具体类型出口**；plan 锁 API 形态时把 `Unpin` 约束面核进去
  （71b3666 彩排「Unpin 定案」即此）。

## 三、WS 鉴权帧前缀对照 server 源码，双形态帧形要分清（T3/T9 实证）

同一 `CanonicalNoncePrefix`（`"aerofold:device-auth:"`，server/internal/auth/nonce.go:26
单一出处）下两个 face 的**帧形不同**：真服务端 WS 鉴权首帧 = 扁平三键
`device_id`/`nonce`/`signature`（+可选 last_seq，`wsAuthFrame`，httpapi/ws.go:70-75，
验签 ws.go:186）；client-mock = 信封形 `{type:"device.auth", payload:{device_id, sig}}`
（client/src/lib/api/ws.ts:152，文件头自注「mock 专形」）。

- 实证：T3 UI 全真接线 + T9 壳层组装测试（commit 9793fc6 / 8e0fb2d）——前缀同源
  但帧形异，照抄 mock 形打真服务端即死。
- 纪律：**双形态 mock 的项目里，「WS 鉴权帧对照 server 源码而非 mock」是硬纪律**；
  mock 形只对 mock 线负责，接线真线前逐字段对 server 结构体 json tag。

## 落地动作（本单元已完成）

- KI-018b 采样登记 + TODO format 行关闭/cache 行触发改写 + 本档与 INDEX 行
  （T8 登记批 commit）。
